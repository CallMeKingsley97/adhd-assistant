//! settings 命名空间：`settings_get` / `settings_set` / `consent_set`。

use std::collections::BTreeMap;

use adhd_domain::error::{AppError, ErrorCode};
use adhd_domain::llm::LlmProfileSummary;
use adhd_domain::settings::{AppSettings, ConsentId, ConsentState, SettingsPatch};
use adhd_store::repo::{consents, settings as repo};

use crate::app_context::AppContext;
use crate::consent_gate::CONSENT_COPY_VERSION;
use crate::events::topic;

/// `settings_get` 的响应：设置本体平铺，额外带上四类同意的当前状态。
///
/// 前端（`SettingsSnapshot`）需要在一次调用里拿到授权表，否则隐私页只能显示
/// 「尚未请求」，重启后重复询问。
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsSnapshot {
    #[serde(flatten)]
    pub settings: AppSettings,
    /// 未授予过任何一项时为空表（而不是缺失字段）。键为 `ConsentId` 的字符串形式。
    pub consents: BTreeMap<String, ConsentState>,
    /// 当前同意文案版本。
    ///
    /// 必须由后端下发：`consent_set` 会校验这个值，前端自己写一份常量迟早
    /// 和后端漂移（曾经就是 `"v1-2026-11"` vs `"v1"`，导致同意永远存不进去、
    /// 捕获主链路被 E010 永久卡死）。
    pub consent_version: String,
    /// `privacy_delete_all` 要求的二次确认令牌。
    ///
    /// 与 `consent_version` 同理，必须由后端下发：前端自己写一份，
    /// 只要两边不一致，「删除全部数据」这个隐私承诺的唯一入口就会永远失败
    /// （曾经就是前端 `"DELETE-ALL"` vs 后端 `"DELETE-ALL-DATA"`）。
    /// 这不是秘密——它的作用是防误触，不是防攻击。
    pub delete_confirm_token: String,
    /// 模型配置摘要（**永不包含 Key**；无配置时为空数组）。
    ///
    /// 独立字段而不是塞进 `AppSettings`：`settings_set` 的 patch 面保持不变，
    /// Key 不会因为设置读写路径外泄。
    #[serde(default)]
    pub llm_profiles: Vec<LlmProfileSummary>,
    /// 当前启用的配置 id；停用时为 `None`（线上是 `null`）。
    #[serde(default)]
    pub llm_active_id: Option<String>,
}

/// 读取全量设置 + 同意状态。
pub async fn get(ctx: &AppContext) -> Result<SettingsSnapshot, AppError> {
    let settings = ctx.settings_now();
    let crypto = ctx.crypto.clone();
    let (consents, profiles, active_id) = ctx.db.read(move |conn| {
        let mut out = BTreeMap::new();
        for id in ConsentId::ALL {
            out.insert(id.as_str().to_string(), consents::get(conn, id)?);
        }
        let profiles = adhd_store::repo::llm::load_profiles(conn, &crypto)?;
        let active_id = adhd_store::repo::llm::active_id(conn)?;
        Ok((out, profiles, active_id))
    })?;
    // 悬空启用项归一化为未启用：与 `routes::llm::load_all` 同口径。
    // 否则配置密文不可解密时，快照会给出一个指向不存在配置的 active id，
    // 前端据此显示「使用中」并误判为已配置（R2-003）。
    let active_id = active_id.filter(|id| profiles.iter().any(|p| p.id == *id));
    let llm_profiles = profiles
        .iter()
        .map(|p| p.summary(active_id.as_deref() == Some(p.id.as_str())))
        .collect();
    Ok(SettingsSnapshot {
        settings,
        consents,
        consent_version: CONSENT_COPY_VERSION.to_string(),
        delete_confirm_token: crate::routes::privacy::expected_token().to_string(),
        llm_profiles,
        llm_active_id: active_id,
    })
}

/// 应用设置补丁。
pub async fn set(ctx: &AppContext, patch: SettingsPatch) -> Result<AppSettings, AppError> {
    // 领域校验：字号范围、日终时间格式等
    let next = validated(ctx, &patch)?;

    let keys = repo::changed_keys(&patch);
    let bar_visible_changed = patch.bar_visible.is_some();
    let previous = ctx.settings_now();

    // 热键变化必须先试注册：注册失败要回滚，不能出现「设置存了但不生效」。
    // 先注册新键再注销旧键，避免中间态里两个键都不可用。
    let hotkey_changes = hotkey_updates(&previous, &next, &patch);
    let mut registered: Vec<String> = Vec::with_capacity(hotkey_changes.len());
    for (action, new_accel) in &hotkey_changes {
        if let Err(err) = ctx.platform.register_hotkey(new_accel, action).await {
            // 前一个动作可能已经注册成功；只回滚**新键**，旧键从未被动过。
            // 少了这一步，一次失败会在系统里留下一个再也注销不掉的热键。
            for accel in registered.iter().rev() {
                let _ = ctx.platform.unregister_hotkey(accel).await;
            }
            // E012（热键冲突）/ E013（权限缺失）由 Platform 映射
            return Err(AppError::from(err).with_key("settings.hotkey_register_failed"));
        }
        registered.push(new_accel.clone());
    }

    let crypto = ctx.crypto.clone();
    let now = ctx.clock.now();
    let apply = ctx
        .db
        .write_tx(move |tx| repo::apply_patch_in_tx(tx, &crypto, &patch, now));
    if let Err(err) = apply {
        // 落库失败：撤销刚刚注册的**新键**，恢复到用户看到的旧状态。
        // 这里注销的必须是新键——注销旧键等于什么都没做，新键会一直占着。
        for accel in registered.iter().rev() {
            let _ = ctx.platform.unregister_hotkey(accel).await;
        }
        return Err(AppError::from(err));
    }

    // 在返回或等待平台动作之前发布新设置并让旧云请求票据失效。
    // 开关发布与提醒准入共享短锁，同一轮调度内关闭/开启也会重置周期。
    ctx.replace_settings(next.clone());
    if previous.cloud_llm_enabled && !next.cloud_llm_enabled {
        ctx.invalidate_ai_requests();
    }

    // 落库成功后才注销旧键
    for (action, _) in &hotkey_changes {
        let _ = ctx
            .platform
            .unregister_hotkey(action_accel(&previous, action))
            .await;
    }
    ctx.bus
        .emit_topic(topic::SETTINGS_CHANGED, serde_json::json!({ "keys": keys }));

    // 通知开关 / 悬浮条可见性这类需要平台配合的项
    if bar_visible_changed {
        let visible = next.bar_visible;
        let _ = ctx.platform.set_bar_visible(visible).await;
    }

    Ok(next)
}

/// 「捕获」热键对应的动作名（与 `src-tauri` 的热键处理器一致）。
const ACTION_CAPTURE: &str = "capture";
/// 「悬浮条显隐」热键对应的动作名。
const ACTION_BAR_TOGGLE: &str = "bar_toggle";

/// 本次补丁里发生变化的 (动作, 新加速键)。
fn hotkey_updates(
    previous: &AppSettings,
    next: &AppSettings,
    patch: &SettingsPatch,
) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if patch.hotkey_capture.is_some() && previous.hotkey_capture != next.hotkey_capture {
        out.push((ACTION_CAPTURE, next.hotkey_capture.clone()));
    }
    if patch.hotkey_bar_toggle.is_some() && previous.hotkey_bar_toggle != next.hotkey_bar_toggle {
        out.push((ACTION_BAR_TOGGLE, next.hotkey_bar_toggle.clone()));
    }
    out
}

/// 取某个动作在给定设置下的加速键。
fn action_accel<'a>(settings: &'a AppSettings, action: &str) -> &'a str {
    match action {
        ACTION_BAR_TOGGLE => settings.hotkey_bar_toggle.as_str(),
        _ => settings.hotkey_capture.as_str(),
    }
}

/// 设置同意状态。
pub async fn set_consent(
    ctx: &AppContext,
    consent_id: ConsentId,
    version: String,
    granted: bool,
) -> Result<ConsentState, AppError> {
    if version != CONSENT_COPY_VERSION {
        return Err(AppError::new(ErrorCode::E001)
            .with_detail(format!("同意文案版本应为 {CONSENT_COPY_VERSION}")));
    }
    let now = ctx.clock.now();
    let version_for_write = version.clone();
    ctx.db.write_tx(move |tx| {
        consents::set_in_tx(tx, consent_id, &version_for_write, granted, now)
    })?;

    if consent_id == ConsentId::CloudLlm && !granted {
        ctx.invalidate_ai_requests();
    }

    // 云端 AI 的同意与 `cloud_llm_enabled` 是两道闸；撤回同意必须同步关掉开关。
    if consent_id == ConsentId::CloudLlm && !granted {
        let patch = SettingsPatch {
            cloud_llm_enabled: Some(false),
            ..Default::default()
        };
        let _ = set(ctx, patch).await;
    }

    let state = ctx.db.read(move |conn| consents::get(conn, consent_id))?;
    // 同意状态属于设置快照的一部分：广播 `settings://changed`，各窗口重载后
    // 才能看到新状态。**不能**广播 `consent://required`——那是「缺同意」的
    // 触发信号，刚点完「同意」又被弹一次同意卡，是对用户操作的反向反馈。
    ctx.bus.emit_topic(
        topic::SETTINGS_CHANGED,
        serde_json::json!({ "keys": ["consents"] }),
    );
    Ok(state)
}

/// 在旧值上应用补丁并做范围校验，返回新快照（不写库）。
fn validated(ctx: &AppContext, patch: &SettingsPatch) -> Result<AppSettings, AppError> {
    let mut next = ctx.settings_now();
    patch.clone().apply_to(&mut next);
    next.validate()?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;

    #[tokio::test]
    async fn defaults_are_private_by_default() {
        let f = fixture();
        let s = get(&f.ctx).await.unwrap().settings;
        assert!(!s.notifications_enabled, "通知默认关闭");
        assert!(!s.telemetry_enabled, "遥测默认关闭");
        assert_eq!(s.asr_mode, adhd_domain::settings::AsrMode::Local);
        assert_eq!(s.tone, adhd_domain::settings::ToneStyle::Gentle);
        // 设计约定：云端开关默认开（境内端点），真正闸门是 CloudLlm 同意（默认未授予）
        assert!(s.cloud_llm_enabled);
        let granted = f
            .ctx
            .db
            .read(|c| consents::is_granted(c, ConsentId::CloudLlm))
            .unwrap();
        assert!(!granted, "云端同意默认未授予，未经同意不得调用");
    }

    #[tokio::test]
    async fn set_persists_and_updates_cache() {
        let f = fixture();
        let next = set(
            &f.ctx,
            SettingsPatch {
                notifications_enabled: Some(true),
                font_scale: Some(1.2),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert!(next.notifications_enabled);
        assert_eq!(next.font_scale, 1.2);

        // 缓存已更新
        assert!(get(&f.ctx).await.unwrap().settings.notifications_enabled);
        // 已落库
        let loaded = f.ctx.db.read(|c| repo::load(c)).unwrap();
        assert!(loaded.notifications_enabled);
        assert_eq!(loaded.font_scale, 1.2);
    }

    #[tokio::test]
    async fn close_behavior_persists_and_broadcasts() {
        use adhd_domain::settings::{CloseBehavior, SettingsPatch};

        let f = fixture();
        let mut rx = f.ctx.bus.subscribe();

        let next = set(
            &f.ctx,
            SettingsPatch {
                close_behavior: Some(CloseBehavior::MinimizeToTray),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(next.close_behavior, CloseBehavior::MinimizeToTray);
        assert_eq!(
            get(&f.ctx).await.unwrap().settings.close_behavior,
            CloseBehavior::MinimizeToTray,
            "缓存必须同步更新"
        );

        let event = rx.try_recv().expect("设置变更后必须广播");
        assert_eq!(event.topic, topic::SETTINGS_CHANGED);
        assert_eq!(event.payload["keys"][0], "close_behavior");

        let loaded = f.ctx.db.read(repo::load).unwrap();
        assert_eq!(
            loaded.close_behavior,
            CloseBehavior::MinimizeToTray,
            "数据库必须与缓存、广播一致"
        );
    }

    #[tokio::test]
    async fn out_of_range_font_scale_is_rejected() {
        let f = fixture();
        let err = set(
            &f.ctx,
            SettingsPatch {
                font_scale: Some(3.0),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::E001);
    }

    #[tokio::test]
    async fn consent_requires_current_version() {
        let f = fixture();
        let err = set_consent(&f.ctx, ConsentId::CloudLlm, "v0".into(), true)
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::E001);
    }

    #[tokio::test]
    async fn changing_hotkey_reregisters_with_platform() {
        let (f, platform) = crate::test_support::fixture_with_platform();
        let old = get(&f.ctx).await.unwrap().settings.hotkey_capture;

        set(
            &f.ctx,
            SettingsPatch {
                hotkey_capture: Some("CmdOrCtrl+Alt+K".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        let calls = platform.calls();
        assert!(
            calls.contains(&"register:capture:CmdOrCtrl+Alt+K".to_string()),
            "改热键必须真的去注册新键，实际调用: {calls:?}"
        );
        assert!(
            calls.contains(&format!("unregister:{old}")),
            "旧键必须注销，否则会同时存在两个热键，实际调用: {calls:?}"
        );
    }

    #[tokio::test]
    async fn hotkey_conflict_leaves_settings_unchanged() {
        let (f, platform) = crate::test_support::fixture_with_platform();
        platform
            .fail_registration
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let before = get(&f.ctx).await.unwrap().settings.hotkey_capture;

        let err = set(
            &f.ctx,
            SettingsPatch {
                hotkey_capture: Some("CmdOrCtrl+Alt+K".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();

        assert_eq!(err.code, ErrorCode::E012, "热键被占用必须返回 E012");
        assert_eq!(
            get(&f.ctx).await.unwrap().settings.hotkey_capture,
            before,
            "注册失败不得写入设置：用户会看到「已保存」但实际没生效"
        );
    }

    #[tokio::test]
    async fn partial_hotkey_failure_unregisters_the_key_it_did_register() {
        // 两个热键一起改，第二个冲突。第一个已经注册进系统了，必须撤掉；
        // 而且注销的必须是**新键**——注销旧键等于什么都没做，新键会一直占着，
        // 用户下次改回来就会被告知「热键被占用」。
        let (f, platform) = crate::test_support::fixture_with_platform();
        platform
            .fail_from_register
            .store(2, std::sync::atomic::Ordering::SeqCst);

        let err = set(
            &f.ctx,
            SettingsPatch {
                hotkey_capture: Some("CmdOrCtrl+Alt+K".into()),
                hotkey_bar_toggle: Some("CmdOrCtrl+Alt+L".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::E012);

        let calls = platform.calls();
        assert!(
            calls.contains(&"register:capture:CmdOrCtrl+Alt+K".to_string()),
            "第一个键应该注册成功，实际调用: {calls:?}"
        );
        assert!(
            calls.contains(&"unregister:CmdOrCtrl+Alt+K".to_string()),
            "失败回滚必须注销刚注册的新键，实际调用: {calls:?}"
        );
        assert!(
            !calls.iter().any(|c| c == "unregister:CmdOrCtrl+Alt+L"),
            "失败的那个键从未注册成功，不该去注销它，实际调用: {calls:?}"
        );

        let after = get(&f.ctx).await.unwrap().settings;
        assert_eq!(
            after.hotkey_capture, "Alt+Shift+Space",
            "失败后设置必须保持原样"
        );
    }

    #[tokio::test]
    async fn settings_get_includes_all_consent_states() {
        let f = fixture();
        let snap = get(&f.ctx).await.unwrap();
        // 四类同意必须全部出现在一次响应里，否则前端隐私页只能显示「尚未请求」
        for id in ConsentId::ALL {
            let state = snap
                .consents
                .get(id.as_str())
                .unwrap_or_else(|| panic!("缺少 {} 的同意状态", id.as_str()));
            assert!(!state.granted, "{} 默认未授予", id.as_str());
        }

        set_consent(
            &f.ctx,
            ConsentId::Telemetry,
            CONSENT_COPY_VERSION.into(),
            true,
        )
        .await
        .unwrap();
        let snap = get(&f.ctx).await.unwrap();
        assert!(snap.consents["telemetry"].granted);
        assert!(!snap.consents["cloud_llm"].granted);
    }

    #[tokio::test]
    async fn snapshot_carries_the_delete_confirm_token_the_purge_expects() {
        // 「删除全部数据」是产品对用户的隐私承诺，也是它唯一的入口。
        // 令牌一旦前后端不一致，真机上就永远删不掉——mock 会放水通过，
        // 所以只能在这里把「下发的令牌 == 校验的令牌」钉死。
        let f = fixture();
        let snap = get(&f.ctx).await.unwrap();
        assert_eq!(
            snap.delete_confirm_token,
            crate::routes::privacy::expected_token()
        );

        // 用下发的令牌必须能真的删成功
        crate::routes::privacy::delete_all(
            &f.ctx,
            crate::routes::privacy::DeleteConfirm {
                token: snap.delete_confirm_token.clone(),
                scope: crate::routes::privacy::DeleteScope::All,
            },
        )
        .await
        .expect("用下发的令牌必须能删除全部数据");
    }

    #[tokio::test]
    async fn snapshot_carries_the_consent_version_the_setter_expects() {
        // 前端必须用后端下发的版本去调 `consent_set`，否则版本一升就全线 E001。
        // 这里断言的是「下发的版本 == 校验用的版本」这个不变量本身。
        let f = fixture();
        let snap = get(&f.ctx).await.unwrap();
        assert_eq!(snap.consent_version, CONSENT_COPY_VERSION);

        let state = set_consent(
            &f.ctx,
            ConsentId::SensitiveHealth,
            snap.consent_version,
            true,
        )
        .await
        .expect("用下发的版本必须能成功写入");
        assert!(state.granted);
        assert_eq!(state.version, CONSENT_COPY_VERSION);
    }

    #[tokio::test]
    async fn granting_consent_broadcasts_settings_changed_not_required() {
        // 设置窗授予 `cloud_llm` 后，主窗必须能通过 `settings://changed`
        // 重载同意状态；否则主窗仍视为未同意，AI 在真实使用路径上不可用。
        // 更不能广播 `consent://required`——刚点完同意又被弹一次。
        let f = fixture();
        let mut rx = f.ctx.bus.subscribe();
        set_consent(
            &f.ctx,
            ConsentId::CloudLlm,
            CONSENT_COPY_VERSION.into(),
            true,
        )
        .await
        .unwrap();

        let event = rx.try_recv().expect("授予同意后必须广播设置变化");
        assert_eq!(event.topic, topic::SETTINGS_CHANGED);
        assert_eq!(event.payload["keys"][0], "consents");

        while let Ok(extra) = rx.try_recv() {
            assert_ne!(
                extra.topic,
                topic::CONSENT_REQUIRED,
                "刚同意完不得再要求同意"
            );
        }
    }

    #[tokio::test]
    async fn snapshot_normalizes_dangling_active_id() {
        // R2-003：配置密文不可读 → 列表为空，但 llm.active_id 行仍在。
        // 快照必须把它归一化为 null，否则前端会显示一个「使用中」的幽灵配置。
        let f = fixture();
        f.ctx
            .db
            .write_tx(|tx| {
                tx.execute(
                    "INSERT INTO settings (key, value_plain, value_enc, updated_at) VALUES (?1, ?2, NULL, ?3)",
                    rusqlite::params![
                        adhd_store::repo::llm::keys::LLM_ACTIVE_ID,
                        "dangling-id",
                        adhd_domain::now().to_rfc3339()
                    ],
                )?;
                Ok(())
            })
            .unwrap();
        let snap = get(&f.ctx).await.unwrap();
        assert!(snap.llm_profiles.is_empty());
        assert!(
            snap.llm_active_id.is_none(),
            "悬空启用项必须下发 null，不能让前端误以为已配置"
        );
    }

    #[tokio::test]
    async fn revoking_cloud_llm_consent_disables_switch() {
        let f = fixture();
        set_consent(
            &f.ctx,
            ConsentId::CloudLlm,
            CONSENT_COPY_VERSION.into(),
            true,
        )
        .await
        .unwrap();
        set(
            &f.ctx,
            SettingsPatch {
                cloud_llm_enabled: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert!(get(&f.ctx).await.unwrap().settings.cloud_llm_enabled);

        let epoch = f.ctx.ai_authorization_epoch();

        set_consent(
            &f.ctx,
            ConsentId::CloudLlm,
            CONSENT_COPY_VERSION.into(),
            false,
        )
        .await
        .unwrap();
        assert!(
            !get(&f.ctx).await.unwrap().settings.cloud_llm_enabled,
            "撤回同意必须同步关闭云端开关"
        );
        assert!(f.ctx.ai_authorization_epoch() > epoch);
    }

    #[tokio::test]
    async fn disabling_cloud_switch_invalidates_existing_requests() {
        let f = fixture();
        let epoch = f.ctx.ai_authorization_epoch();
        set(&f.ctx, SettingsPatch {
            cloud_llm_enabled: Some(false),
            ..Default::default()
        }).await.unwrap();
        assert!(f.ctx.ai_authorization_epoch() > epoch);
        let closed_epoch = f.ctx.ai_authorization_epoch();
        set(&f.ctx, SettingsPatch {
            font_scale: Some(1.1),
            ..Default::default()
        }).await.unwrap();
        assert_eq!(f.ctx.ai_authorization_epoch(), closed_epoch);
    }
}
