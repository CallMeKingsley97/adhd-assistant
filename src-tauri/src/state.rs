//! Tauri 侧的应用状态与启动装配。

use std::sync::Arc;

use adhd_domain::settings::AppSettings;
use adhd_shell::platform::Platform;
use adhd_shell::AppContext;
use adhd_store::actor::{open_connection, DbClient};
use adhd_store::crypto::Crypto;
use adhd_store::migrate;
use tauri::{AppHandle, Manager};

use crate::platform::TauriPlatform;

/// 命令层共享状态（Tauri managed state）。
pub struct TauriState {
    pub ctx: AppContext,
}

impl TauriState {
    /// 完整启动：建库 → 迁移 → 载设置 → 装配上下文。
    pub fn bootstrap(app: &AppHandle) -> Result<Self, Box<dyn std::error::Error>> {
        let data_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| format!("resolve app data dir: {e}"))?;
        std::fs::create_dir_all(&data_dir)?;
        let db_path = data_dir.join(adhd_store::DB_FILE);
        let db_url = db_path.to_string_lossy().to_string();

        // 崩溃日志目录与 panic hook 必须在最早装好
        adhd_shell::crash::install_hook(data_dir.clone());

        let writer = open_connection(&db_url, false)?;
        migrate::apply(&writer)?;

        // 主密钥：Keychain 失败时降级到进程内临时密钥（不阻塞启动）
        let crypto = Crypto::from_keychain();
        if crypto.is_ephemeral() {
            tracing::warn!(
                target: "adhd_tauri",
                "keychain unavailable; using ephemeral key (existing ciphertext unreadable this run)"
            );
        }

        let settings = adhd_store::repo::settings::load(&writer).unwrap_or_default();
        let db = DbClient::start(writer, &db_url)?;

        let platform: Arc<dyn Platform> = Arc::new(TauriPlatform::new(app.clone()));
        let clock = adhd_shell::Clock::real();
        let today = clock.today_local().to_string();
        let mut ctx = AppContext::new(
            db.clone(),
            settings,
            platform,
            clock,
            crypto,
        );

        // AI 增强是可选接线：配置齐全才注入，否则保持规则模式。
        // 这一步不能省——`ctx.ai` 为 `None` 时 `spawn_enhancement` 直接返回，
        // 生产环境就永远收不到 `breakdown://chunk|done`。
        // 当日已用配额从 `ai_usage` 恢复，重启不会白送额度。
        if let Some(ai) = crate::ai_bootstrap::build_ai_runtime(&db, &today) {
            ctx = ctx.with_ai(ai);
        }

        Ok(Self { ctx })
    }
}

/// 启动后的异步收尾：恢复草稿提示、注册热键、启动调度循环。
pub async fn after_setup(ctx: &AppContext) {
    // 启动恢复（只提示，不自动恢复计时）
    match adhd_shell::crash::recover_on_startup(&ctx.db, &ctx.crypto) {
        Ok(recovery) => {
            if let Some(key) = adhd_shell::crash::recovery_hint_key(&recovery) {
                tracing::info!(target: "adhd_tauri", hint = key, "startup recovery available");
                ctx.bus.emit_topic(
                    adhd_shell::events::topic::SETTINGS_CHANGED,
                    serde_json::json!({ "recoveryHint": key }),
                );
            }
        }
        Err(err) => {
            tracing::warn!(target: "adhd_tauri", code = %err.code, "recovery failed");
        }
    }

    // 热键注册（冲突只记日志，不阻断启动）
    let s: AppSettings = ctx.settings_now();
    for (accel, action) in [
        (s.hotkey_capture.as_str(), "capture"),
        (s.hotkey_bar_toggle.as_str(), "bar_toggle"),
    ] {
        if let Err(err) = ctx.platform.register_hotkey(accel, action).await {
            tracing::warn!(target: "adhd_tauri", accel, error = %err, "hotkey registration failed");
        }
    }

    // 悬浮条可见性
    let _ = ctx.platform.set_bar_visible(s.bar_visible).await;
}
