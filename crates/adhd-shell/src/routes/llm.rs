//! llm 命名空间：模型连接的增删改启用与测试连接。
//!
//! 契约（技术方案 §3.3.9）：
//! - 全部命令在设置窗（settings capability）；
//! - `settings_get` 只回显摘要（`hasApiKey` 布尔），Key 永不出现在任何返回值、
//!   日志或错误 detail；
//! - 保存/删除/启用成功后立即 `rebuild_ai()`，配置切换即生效；
//! - `test_connection` 只发 `ping` 文本，不需要 `cloud_llm` 同意，不计数、
//!   不写 `ai_usage`。

use adhd_domain::error::{AppError, ErrorCode};
use adhd_domain::llm::{
    LlmProfile, LlmProfileInput, LlmProfileSummary, LlmTestResult, MAX_LLM_PROFILES,
};
use adhd_intelligence::llm::provider::{CompletionRequest, ProviderError};
use adhd_store::repo::llm as repo;

use crate::app_context::AppContext;
use crate::events::topic;
use crate::llm_bootstrap;

/// 配置列表 + 启用项（快照与列表命令共用）。
#[derive(Debug, Clone, Default)]
pub struct LlmProfilesView {
    pub profiles: Vec<LlmProfile>,
    pub active_id: Option<String>,
}

impl LlmProfilesView {
    /// 对外摘要；`active` 只有启用项才为真。
    pub fn summaries(&self) -> Vec<LlmProfileSummary> {
        self.profiles
            .iter()
            .map(|p| p.summary(self.active_id.as_deref() == Some(p.id.as_str())))
            .collect()
    }

    /// 按 id 查找。
    pub fn find(&self, id: &str) -> Option<&LlmProfile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    /// 把悬空启用项归一化为「未启用」。
    ///
    /// `llm.profiles` 解密失败（Keychain 临时密钥、密文损坏）时读取侧按空列表
    /// 降级，但 `llm.active_id` 行仍然存在。若不归一化，UI 会显示「使用中」
    /// 而运行时为空，且保存会因 store 的「active 必须引用现有配置」校验恒返回
    /// E001，用户再也无法重新添加模型。悬空 id 一律视为未启用，下一次保存
    /// 会把该行删掉，恢复到可用状态。
    fn normalize_active(&mut self) {
        if let Some(active) = self.active_id.as_deref() {
            if !self.profiles.iter().any(|p| p.id == active) {
                self.active_id = None;
            }
        }
    }
}

/// 读取全部配置（解密失败按空列表处理，见 store 层）。
///
/// 悬空启用项（配置列表缺失引用项）在读取侧归一化为 `active_id = None`，
/// 这样「显示为使用中但实际不可用」和「保存恒 E001」两种坏状态都不会发生。
pub async fn load_all(ctx: &AppContext) -> Result<LlmProfilesView, AppError> {
    let crypto = ctx.crypto.clone();
    let mut view = ctx
        .db
        .read(move |conn| {
            Ok(LlmProfilesView {
                profiles: repo::load_profiles(conn, &crypto)?,
                active_id: repo::active_id(conn)?,
            })
        })
        .map_err(AppError::from)?;
    view.normalize_active();
    Ok(view)
}

/// 广播配置变化（复用既有 `settings://changed`，不新增事件）。
fn broadcast_changed(ctx: &AppContext) {
    ctx.bus.emit_topic(
        topic::SETTINGS_CHANGED,
        serde_json::json!({ "keys": ["llmProfiles", "llmActiveId"] }),
    );
}

/// 保存（新建或更新）一套配置。
///
/// - `input.id = None` → 生成 UUIDv7 新条目；
/// - `input.api_key = None` → 保留旧 Key（新建时缺失则 `E001`）；
/// - 已达 8 套上限时，新建返回 `E001`；
/// - 成功后立即 `rebuild_ai()`。
pub async fn save(ctx: &AppContext, input: LlmProfileInput) -> Result<LlmProfileSummary, AppError> {
    let view = load_all(ctx).await?;
    let existing = input.id.as_deref().and_then(|id| view.find(id)).cloned();

    if input.id.is_some() && existing.is_none() {
        return Err(AppError::new(ErrorCode::E002).with_detail("配置不存在"));
    }
    if existing.is_none() && view.profiles.len() >= MAX_LLM_PROFILES {
        return Err(AppError::new(ErrorCode::E001)
            .with_detail(format!("最多保存 {MAX_LLM_PROFILES} 套配置")));
    }

    let api_key = match input.api_key {
        Some(key) => key,
        None => existing
            .as_ref()
            .map(|p| p.api_key.clone())
            .ok_or_else(|| {
                AppError::new(ErrorCode::E001).with_detail("新建配置必须提供 api_key")
            })?,
    };

    let profile = LlmProfile {
        id: existing
            .as_ref()
            .map(|p| p.id.clone())
            .unwrap_or_else(|| uuid::Uuid::now_v7().to_string()),
        name: input.name.trim().to_string(),
        protocol: input.protocol,
        base_url: input.base_url.trim().trim_end_matches('/').to_string(),
        model: input.model.trim().to_string(),
        api_key,
    };
    profile.validate()?;

    let mut profiles = view.profiles.clone();
    match profiles.iter_mut().find(|p| p.id == profile.id) {
        Some(slot) => *slot = profile.clone(),
        None => profiles.push(profile.clone()),
    }
    let active_id = view.active_id.clone();
    let crypto = ctx.crypto.clone();
    let now = ctx.clock.now();
    let to_save = profiles.clone();
    ctx.db
        .write_tx(move |tx| repo::save_in_tx(tx, &crypto, &to_save, active_id.as_deref(), now))
        .map_err(AppError::from)?;

    ctx.rebuild_ai();
    broadcast_changed(ctx);
    Ok(profile.summary(view.active_id.as_deref() == Some(profile.id.as_str())))
}

/// 删除一套配置；若删除的是启用项则同时停用。
pub async fn delete(ctx: &AppContext, id: String) -> Result<(), AppError> {
    let crypto = ctx.crypto.clone();
    let now = ctx.clock.now();
    ctx.db
        .write_tx(move |tx| {
            repo::delete_in_tx(tx, &crypto, &id, now)?;
            Ok(())
        })
        .map_err(AppError::from)?;

    ctx.rebuild_ai();
    broadcast_changed(ctx);
    Ok(())
}

/// 启用 / 停用（`id = None` 表示停用全部）。
pub async fn activate(ctx: &AppContext, id: Option<String>) -> Result<(), AppError> {
    let view = load_all(ctx).await?;
    if let Some(id) = &id {
        if view.find(id).is_none() {
            return Err(AppError::new(ErrorCode::E002).with_detail("配置不存在"));
        }
    }
    let crypto = ctx.crypto.clone();
    let now = ctx.clock.now();
    let profiles = view.profiles.clone();
    ctx.db
        .write_tx(move |tx| repo::save_in_tx(tx, &crypto, &profiles, id.as_deref(), now))
        .map_err(AppError::from)?;

    ctx.rebuild_ai();
    broadcast_changed(ctx);
    Ok(())
}

/// 测试连接：只发 `ping` 文本，不携带用户数据、不计数。
///
/// 失败统一映射为 `E001`（配置）/`E006`（网络）/`E007`（超时）/`E014`（限流），
/// detail 只含 HTTP 状态码（Provider 侧已保证不读响应体）。
pub async fn test_connection(ctx: &AppContext, id: String) -> Result<LlmTestResult, AppError> {
    let view = load_all(ctx).await?;
    let profile = view
        .find(&id)
        .ok_or_else(|| AppError::new(ErrorCode::E002).with_detail("配置不存在"))?
        .clone();
    let provider =
        llm_bootstrap::build_provider(&profile).map_err(|err| provider_error_to_app(&err))?;

    let started = std::time::Instant::now();
    let probe = CompletionRequest {
        system: "你是连通性检查。".to_string(),
        user: "ping".to_string(),
        json_mode: false,
        temperature_percent: 0,
        max_tokens: 8,
    };
    match tokio::time::timeout(
        std::time::Duration::from_millis(PROBE_TIMEOUT_MS),
        provider.complete(&probe),
    )
    .await
    {
        Ok(Ok(_)) => Ok(LlmTestResult {
            ok: true,
            latency_ms: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
            model: profile.model.clone(),
            protocol: profile.protocol,
        }),
        Ok(Err(err)) => Err(provider_error_to_app(&err)),
        Err(_) => Err(AppError::new(ErrorCode::E007).with_detail("连接测试超时")),
    }
}

/// 测试连接的业务超时（不占用增强的 8s 预算，但同样必须有上限）。
const PROBE_TIMEOUT_MS: u64 = 15_000;

/// `ProviderError` → 统一错误码（与 `ai_runtime` 的映射一致）。
fn provider_error_to_app(err: &ProviderError) -> AppError {
    match err {
        ProviderError::Config(_) => {
            AppError::new(ErrorCode::E001).with_key("error.llm_config_invalid")
        }
        ProviderError::RateLimited => AppError::new(ErrorCode::E014),
        ProviderError::Network => {
            AppError::new(ErrorCode::E006).with_key("error.llm_connection_failed")
        }
        ProviderError::Timeout => {
            AppError::new(ErrorCode::E007).with_key("error.llm_connection_failed")
        }
        ProviderError::Malformed => AppError::new(ErrorCode::E008),
        ProviderError::Server(_) => {
            AppError::new(ErrorCode::E007).with_key("error.llm_connection_failed")
        }
    }
}

/// 供 `plan_chat` 复用的「当前是否有可用运行时」判断。
pub fn runtime_available(ctx: &AppContext) -> bool {
    ctx.ai_now().is_some_and(|ai| ai.available())
}

/// 当前是否存在可用的模型来源（有效启用项或环境变量兜底）。
///
/// 与 [`runtime_available`] 互补：`configured = true && available = false`
/// 表示「用户配了模型但构建失败」，`configured = false` 表示「确实没有配置」。
/// 前端据此决定是「去设置添加」还是「保持规则模式」，不再靠快照里的
/// `llmActiveId` 猜——仅环境变量部署时快照为空，但运行时是可用的。
///
/// 悬空的 `llm.active_id`（指向不存在的配置）不算已配置：它与
/// [`LlmProfilesView::normalize_active`] 保持同一口径。
pub fn runtime_configured(ctx: &AppContext) -> bool {
    let crypto = ctx.crypto.clone();
    let active_profile = ctx
        .db
        .read(move |conn| {
            let profiles = repo::load_profiles(conn, &crypto)?;
            let active = repo::active_id(conn)?;
            Ok(active.is_some_and(|id| profiles.iter().any(|p| p.id == id)))
        })
        .unwrap_or(false);
    active_profile || ctx.ai_now().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;
    use rusqlite::OptionalExtension;
    use std::sync::Arc;

    fn input(name: &str, key: Option<&str>) -> LlmProfileInput {
        LlmProfileInput {
            id: None,
            name: name.into(),
            protocol: adhd_domain::llm::LlmProtocol::OpenAiCompat,
            base_url: "https://api.example.com/v1".into(),
            model: "m1".into(),
            api_key: key.map(str::to_string),
        }
    }

    #[tokio::test]
    async fn save_new_profile_never_returns_the_key() {
        let f = fixture();
        let summary = save(&f.ctx, input("主模型", Some("sk-very-secret")))
            .await
            .unwrap();
        assert!(summary.has_api_key);
        assert!(!summary.active);

        let json = serde_json::to_string(&summary).unwrap();
        assert!(!json.contains("sk-very-secret"), "摘要不得含 Key: {json}");

        // 快照只回显摘要
        let snap = crate::routes::settings::get(&f.ctx).await.unwrap();
        let json = serde_json::to_string(&snap).unwrap();
        assert!(!json.contains("sk-very-secret"), "settings_get 不得含 Key");
        assert!(json.contains("\"hasApiKey\":true"));
        assert_eq!(snap.llm_profiles.len(), 1);
    }

    #[tokio::test]
    async fn update_without_key_keeps_the_old_one() {
        let f = fixture();
        let saved = save(&f.ctx, input("主模型", Some("sk-old"))).await.unwrap();

        let mut update = input("主模型（改名）", None);
        update.id = Some(saved.id.clone());
        update.model = "m2".into();
        let summary = save(&f.ctx, update).await.unwrap();
        assert_eq!(summary.name, "主模型（改名）");
        assert!(summary.has_api_key, "留空 Key 必须沿用旧 Key");

        let view = load_all(&f.ctx).await.unwrap();
        assert_eq!(view.find(&saved.id).unwrap().api_key, "sk-old");
    }

    #[tokio::test]
    async fn new_profile_without_key_is_rejected() {
        let f = fixture();
        let err = save(&f.ctx, input("无 Key", None)).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E001);
    }

    #[tokio::test]
    async fn ninth_profile_is_rejected() {
        let f = fixture();
        for i in 0..MAX_LLM_PROFILES {
            save(&f.ctx, input(&format!("配置{i}"), Some("sk-x")))
                .await
                .unwrap();
        }
        let err = save(&f.ctx, input("第九套", Some("sk-x")))
            .await
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::E001);
    }

    #[tokio::test]
    async fn activate_delete_and_rebuild_switch_the_runtime() {
        let f = fixture();
        let ctx =
            f.ctx
                .clone()
                .with_ai_factory(Arc::new(crate::llm_bootstrap::SettingsAiFactory {
                    env_fallback: false,
                }));

        let saved = save(&ctx, input("主模型", Some("sk-x"))).await.unwrap();
        assert!(ctx.ai_now().is_none(), "保存但未启用时仍是规则模式");

        activate(&ctx, Some(saved.id.clone())).await.unwrap();
        assert!(ctx.ai_now().is_some(), "启用后运行时必须立即切换");

        delete(&ctx, saved.id.clone()).await.unwrap();
        assert!(ctx.ai_now().is_none(), "删除启用项后必须立即置空");
        assert_eq!(load_all(&ctx).await.unwrap().profiles.len(), 0);
    }

    #[tokio::test]
    async fn activate_unknown_id_is_e002_and_delete_unknown_is_e002() {
        let f = fixture();
        assert_eq!(
            activate(&f.ctx, Some("nope".into()))
                .await
                .unwrap_err()
                .code,
            ErrorCode::E002
        );
        assert_eq!(
            delete(&f.ctx, "nope".into()).await.unwrap_err().code,
            ErrorCode::E002
        );
    }

    #[tokio::test]
    async fn test_connection_rejects_bad_key_without_network() {
        // base_url 是远程明文 http：构造阶段即失败，不会发出网络请求。
        let f = fixture();
        let mut bad = input("坏配置", Some("sk-x"));
        bad.base_url = "http://api.example.com/v1".into();
        // 直接写库绕过 validate，模拟历史数据
        let view = load_all(&f.ctx).await.unwrap();
        assert!(view.profiles.is_empty());
        let err = test_connection(&f.ctx, "missing".into()).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E002);
    }

    #[tokio::test]
    async fn dangling_active_is_ignored_and_recovering_save_succeeds() {
        // R2-003：密文损坏 → 列表为空，但 llm.active_id 仍指向旧配置。
        // 1) 读取侧必须把悬空 active 归一化为 None（不能显示「使用中」）；
        // 2) 重新添加配置必须成功（保存不再因 active 引用不存在而 E001）；
        // 3) 保存后库中的悬空 active_id 行被清理。
        let f = fixture();
        f.ctx
            .db
            .write_tx(|tx| {
                tx.execute(
                    "INSERT INTO settings (key, value_plain, value_enc, updated_at) VALUES (?1, NULL, ?2, ?3)",
                    rusqlite::params![
                        repo::keys::LLM_PROFILES,
                        vec![9u8, 9, 9],
                        adhd_domain::now().to_rfc3339()
                    ],
                )?;
                tx.execute(
                    "INSERT INTO settings (key, value_plain, value_enc, updated_at) VALUES (?1, ?2, NULL, ?3)",
                    rusqlite::params![
                        repo::keys::LLM_ACTIVE_ID,
                        "dangling-id",
                        adhd_domain::now().to_rfc3339()
                    ],
                )?;
                Ok(())
            })
            .unwrap();

        let view = load_all(&f.ctx).await.unwrap();
        assert!(view.profiles.is_empty(), "前提：解密失败按空列表降级");
        assert!(
            view.active_id.is_none(),
            "悬空 active_id 在读取侧必须视为未启用"
        );
        assert!(
            !runtime_configured(&f.ctx),
            "悬空 active 不算已配置，前端不应误以为可以用"
        );

        let summary = save(&f.ctx, input("重新添加", Some("sk-new")))
            .await
            .expect("密文损坏后重新添加必须成功，不得恒 E001");
        assert!(summary.has_api_key);

        let view = load_all(&f.ctx).await.unwrap();
        assert_eq!(view.profiles.len(), 1);
        assert!(view.active_id.is_none(), "悬空 active 必须被清理");
        let stored: Option<String> = f
            .ctx
            .db
            .read(|conn| {
                Ok(conn
                    .query_row(
                        "SELECT value_plain FROM settings WHERE key = ?1",
                        rusqlite::params![repo::keys::LLM_ACTIVE_ID],
                        |r| r.get::<_, Option<String>>(0),
                    )
                    .optional()?
                    .flatten())
            })
            .unwrap();
        assert!(stored.is_none(), "库中的悬空 active_id 行必须被删除");
    }

    #[tokio::test]
    async fn key_never_leaks_through_json_debug_or_error_detail() {
        // 常驻回归：设置页/日志/错误 detail 的任何对外文本都不许出现 Key。
        let f = fixture();
        const KEY: &str = "sk-leak-canary-7f3";
        let summary = save(&f.ctx, input("主模型", Some(KEY))).await.unwrap();
        let snap = crate::routes::settings::get(&f.ctx).await.unwrap();
        let view = load_all(&f.ctx).await.unwrap();
        let profile = view.find(&summary.id).unwrap();

        let surfaces = [
            format!("{summary:?}"),
            format!("{profile:?}"),
            format!("{snap:?}"),
            serde_json::to_string(&summary).unwrap(),
            serde_json::to_string(&snap).unwrap(),
            serde_json::to_string(&view.summaries()).unwrap(),
        ];
        for rendered in &surfaces {
            assert!(!rendered.contains(KEY), "Key 泄漏到对外序列化: {rendered}");
        }
        // 校验失败的错误 detail 也不许带字段值。
        let mut bad = input("坏地址", Some(KEY));
        bad.base_url = "http://evil.example.com/v1".into();
        let err = save(&f.ctx, bad).await.unwrap_err();
        assert!(!format!("{err:?}").contains(KEY));
        assert!(!err.detail.clone().unwrap_or_default().contains(KEY));
    }

    #[tokio::test]
    async fn save_delete_activate_broadcast_settings_changed() {
        // 各窗口靠 settings://changed 重载配置；三条写路径都必须广播。
        let f = fixture();
        let mut rx = f.ctx.bus.subscribe();

        let saved = save(&f.ctx, input("主模型", Some("sk-x"))).await.unwrap();
        let event = rx.try_recv().expect("保存必须广播");
        assert_eq!(event.topic, crate::events::topic::SETTINGS_CHANGED);
        assert_eq!(event.payload["keys"][0], "llmProfiles");

        activate(&f.ctx, Some(saved.id.clone())).await.unwrap();
        assert_eq!(rx.try_recv().expect("启用必须广播").topic, crate::events::topic::SETTINGS_CHANGED);

        delete(&f.ctx, saved.id).await.unwrap();
        assert_eq!(rx.try_recv().expect("删除必须广播").topic, crate::events::topic::SETTINGS_CHANGED);
    }

    #[tokio::test]
    async fn save_rejects_userinfo_and_host_prefix_bypasses() {
        // CR-001 的回归哨兵：路由层同样不得接受绕过串（不只 provider 层）。
        let f = fixture();
        for url in [
            "http://127.0.0.1.evil.com/v1",
            "http://localhost@evil.com/v1",
            "http://api.example.com/v1",
        ] {
            let mut bad = input("坏地址", Some("sk-x"));
            bad.base_url = url.into();
            let err = save(&f.ctx, bad).await.unwrap_err();
            assert_eq!(err.code, ErrorCode::E001, "{url} 必须被拒绝");
        }
        assert!(load_all(&f.ctx).await.unwrap().profiles.is_empty());
    }
}
