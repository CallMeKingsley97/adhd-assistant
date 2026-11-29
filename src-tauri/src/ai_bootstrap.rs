//! AI 增强运行时的启动装配。
//!
//! 规则引擎永远是兜底；这里的职责只是**把可选的 AI 接进来**：
//! 配置齐全就注入 `ProviderRuntime`，缺任何一项就保持规则模式（`ctx.ai = None`），
//! 应用照常可用。因此本模块的所有失败路径都是 `warn` + `None`，不阻断启动。
//!
//! 配置来源故意只走环境变量：
//! - 密钥不进仓库、不进配置文件、不进日志（`ProviderConfig` 的 `Debug` 也会隐藏它）；
//! - MVP 阶段没有可用的「模型设置页」，环境变量是唯一不需要改代码的注入点；
//! - 接入正式供应商后，`base_url`/`model` 可迁到设置表，`api_key` 迁到 Keychain。

use std::sync::Arc;

use adhd_intelligence::llm::provider::ProviderConfig;
use adhd_intelligence::llm::providers::openai_compat::OpenAiCompatProvider;
use adhd_shell::ai_runtime::{AiRuntime, ProviderRuntime, UsageSink};
use adhd_store::actor::DbClient;

/// 环境变量名（写进 api-docs，改动即破坏契约）。
const ENV_BASE_URL: &str = "ADHD_LLM_BASE_URL";
const ENV_MODEL: &str = "ADHD_LLM_MODEL";
const ENV_API_KEY: &str = "ADHD_LLM_API_KEY";

/// `ai_usage.provider` 的取值。不做真实计费，只按 provider 维度累计次数。
const PROVIDER_ID: &str = "openai_compat";

/// 用量落库：每次成功拿到额度后写一行 `ai_usage`。
///
/// 没有它，「当日 40 次」只在内存里，重启就复活；`ai_usage` 表也永远为空。
struct DbUsageSink {
    db: DbClient,
}

impl UsageSink for DbUsageSink {
    fn record(&self, day: &str) {
        let day = day.to_string();
        let now = adhd_domain::now();
        let result = self.db.write_tx(move |tx| {
            adhd_store::repo::ai::usage_add_in_tx(tx, &day, PROVIDER_ID, 0, 0, now)
        });
        if let Err(err) = result {
            // 落库失败不影响本次增强，但必须留痕：否则配额会静默退化成内存态。
            tracing::warn!(target: "adhd_tauri", code = %err.code(), "ai usage persist failed");
        }
    }
}

/// 按环境变量装配 AI 运行时；未配置或配置非法时返回 `None`。
///
/// `db` / `today` 用于恢复当日已用配额：启动时从 `ai_usage` 读回，
/// 每次调用再写回。
pub fn build_ai_runtime(db: &DbClient, today: &str) -> Option<Arc<dyn AiRuntime>> {
    let (Ok(base_url), Ok(model), Ok(api_key)) = (
        std::env::var(ENV_BASE_URL),
        std::env::var(ENV_MODEL),
        std::env::var(ENV_API_KEY),
    ) else {
        // 未配置不是错误：规则模式本身就是可用状态。
        tracing::info!(
            target: "adhd_tauri",
            "AI enhancement disabled (set {ENV_BASE_URL}/{ENV_MODEL}/{ENV_API_KEY} to enable)"
        );
        return None;
    };

    let used_today = db
        .read(|conn| adhd_store::repo::ai::usage_today(conn, today))
        .unwrap_or_else(|err| {
            tracing::warn!(target: "adhd_tauri", code = %err.code(), "ai usage load failed");
            0
        });

    let cfg = ProviderConfig {
        base_url,
        model,
        api_key,
        timeout_total_ms: ProviderConfig::DEFAULT_TOTAL_TIMEOUT_MS,
        timeout_first_token_ms: ProviderConfig::DEFAULT_FIRST_TOKEN_TIMEOUT_MS,
    };

    match OpenAiCompatProvider::new(cfg) {
        Ok(provider) => {
            tracing::info!(
                target: "adhd_tauri",
                used_today,
                "AI enhancement enabled"
            );
            let runtime = ProviderRuntime::with_usage(Arc::new(provider), used_today, today)
                .with_usage_sink(Arc::new(DbUsageSink { db: db.clone() }));
            Some(Arc::new(runtime) as Arc<dyn AiRuntime>)
        }
        Err(err) => {
            // 配置里有敏感值，日志只写错误种类，不写内容。
            tracing::warn!(target: "adhd_tauri", error = %err, "AI config rejected; staying in rule mode");
            None
        }
    }
}
