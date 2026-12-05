//! AI 运行时装配：设置优先，环境变量兜底（技术方案 §3.3.6）。
//!
//! `src-tauri` 只注入一个无状态的 [`SettingsAiFactory`]；每次
//! [`crate::AppContext::rebuild_ai`] 都从这里重新读 KV 并装配 Provider。
//! 因此「保存/启用/删除配置」不需要重启，也不依赖 Tauri。
//!
//! 优先级（不可交换）：
//! 1. `llm.profiles` 非空 → 只认启用项；启用项缺失/已删/构建失败一律 `None`
//!    （**不回落环境变量**：用户以为自己配了、实际却在用环境变量是最坏的误导）。
//! 2. 配置列表为空且 `env_fallback` → 读 `ADHD_LLM_*`，保持既有部署方式可用。
//!
//! 安全约束：Key 只从解密后的配置进入 `ProviderConfig`（其 `Debug` 已打码），
//! 本模块任何日志都不打印配置内容。

use std::sync::Arc;

use adhd_domain::llm::{LlmProfile, LlmProtocol};
use adhd_intelligence::llm::provider::{LlmProvider, ProviderConfig, ProviderError};
use adhd_intelligence::llm::providers::{AnthropicProvider, OpenAiCompatProvider};
use adhd_store::actor::DbClient;
use adhd_store::repo::llm as profile_repo;

use crate::ai_runtime::{AiRuntime, ProviderRuntime, UsageSink};
use crate::app_context::{AiRuntimeFactory, AppContext};

/// 环境变量名（写进 api-docs，改动即破坏契约）。
pub const ENV_BASE_URL: &str = "ADHD_LLM_BASE_URL";
pub const ENV_MODEL: &str = "ADHD_LLM_MODEL";
pub const ENV_API_KEY: &str = "ADHD_LLM_API_KEY";

/// HTTP 客户端层总超时：放宽到 25s，业务超时由 `BudgetPolicy` 的 tokio
/// timeout 控制（增强 8s / L3 12s，对话 20s）。
const HTTP_TIMEOUT_MS: u64 = 25_000;
/// 首 token 超时。
const FIRST_TOKEN_TIMEOUT_MS: u64 = 3_000;

/// 设置优先的运行时工厂。
pub struct SettingsAiFactory {
    /// 仅当配置列表为空时，才回落到环境变量。
    pub env_fallback: bool,
}

impl AiRuntimeFactory for SettingsAiFactory {
    fn build(&self, ctx: &AppContext) -> Option<Arc<dyn AiRuntime>> {
        let crypto = ctx.crypto.clone();
        let loaded = ctx
            .db
            .read(move |conn| {
                Ok((
                    profile_repo::load_profiles(conn, &crypto)?,
                    profile_repo::active_id(conn)?,
                ))
            })
            .inspect_err(|err| {
                tracing::warn!(
                    target: "adhd_shell::llm_bootstrap",
                    code = %err.code(),
                    "llm profiles load failed; staying in rule mode"
                );
            })
            .ok()?;
        let (profiles, active) = loaded;
        // 与调度器/`DbUsageSink` 同一个「今日」口径：`ai_usage` 的写入日是
        // 本地日期（见 `budget.day_key()`），种子查询必须一致，否则本地
        // 00:00–08:00 重启会把当日已用额度读丢、反复刷新配额。
        let today = ctx.today_local().to_string();

        if !profiles.is_empty() {
            let Some(active) = active else {
                // 用户明确停用了全部配置：保持规则模式，不回落到环境变量。
                return None;
            };
            let Some(profile) = profiles.iter().find(|p| p.id == active) else {
                tracing::warn!(
                    target: "adhd_shell::llm_bootstrap",
                    "active llm profile missing; staying in rule mode"
                );
                return None;
            };
            match build_provider(profile) {
                Ok(provider) => return Some(build_enhance_runtime(provider, &ctx.db, &today, ctx.ai_authorization())),
                Err(err) => {
                    // 配置含敏感值，只记录错误种类，不记录内容。
                    tracing::warn!(
                        target: "adhd_shell::llm_bootstrap",
                        error = %err,
                        "llm profile rejected; staying in rule mode"
                    );
                    return None;
                }
            }
        }

        if !self.env_fallback {
            return None;
        }
        let provider = build_from_env()?;
        Some(build_enhance_runtime(provider, &ctx.db, &today, ctx.ai_authorization()))
    }
}

/// 按环境变量装配 Provider；未配置或配置非法时返回 `None`。
///
/// 未配置不是错误：规则模式本身就是可用状态。
pub fn build_from_env() -> Option<Arc<dyn LlmProvider>> {
    let (Ok(base_url), Ok(model), Ok(api_key)) = (
        std::env::var(ENV_BASE_URL),
        std::env::var(ENV_MODEL),
        std::env::var(ENV_API_KEY),
    ) else {
        tracing::info!(
            target: "adhd_shell::llm_bootstrap",
            "AI enhancement disabled (set {ENV_BASE_URL}/{ENV_MODEL}/{ENV_API_KEY} to enable)"
        );
        return None;
    };

    let cfg = ProviderConfig {
        base_url,
        model,
        api_key,
        timeout_total_ms: HTTP_TIMEOUT_MS,
        timeout_first_token_ms: FIRST_TOKEN_TIMEOUT_MS,
    };
    match OpenAiCompatProvider::new(cfg) {
        Ok(provider) => Some(Arc::new(provider) as Arc<dyn LlmProvider>),
        Err(err) => {
            tracing::warn!(
                target: "adhd_shell::llm_bootstrap",
                error = %err,
                "env AI config rejected; staying in rule mode"
            );
            None
        }
    }
}

/// 按协议分派具体 Provider（两者都先做 `ProviderConfig::validate`）。
pub fn build_provider(profile: &LlmProfile) -> Result<Arc<dyn LlmProvider>, ProviderError> {
    profile
        .validate()
        .map_err(|_| ProviderError::Config("llm profile invalid".into()))?;
    let cfg = ProviderConfig {
        base_url: profile.base_url.trim().trim_end_matches('/').to_string(),
        model: profile.model.trim().to_string(),
        api_key: profile.api_key.clone(),
        timeout_total_ms: HTTP_TIMEOUT_MS,
        timeout_first_token_ms: FIRST_TOKEN_TIMEOUT_MS,
    };
    match profile.protocol {
        LlmProtocol::OpenAiCompat => Ok(Arc::new(OpenAiCompatProvider::new(cfg)?)),
        LlmProtocol::AnthropicMessages => Ok(Arc::new(AnthropicProvider::new(cfg)?)),
    }
}

/// 用 Provider 包装出带预算、用量落库的增强运行时。
pub fn build_enhance_runtime(
    provider: Arc<dyn LlmProvider>,
    db: &DbClient,
    today: &str,
    authorization: crate::app_context::AiAuthorization,
) -> Arc<dyn AiRuntime> {
    let used_today = db
        .read(|conn| adhd_store::repo::ai::usage_today(conn, today))
        .unwrap_or_else(|err| {
            tracing::warn!(
                target: "adhd_shell::llm_bootstrap",
                code = %err.code(),
                "ai usage load failed"
            );
            0
        });
    let provider_id = provider.name().to_string();
    let runtime = ProviderRuntime::with_usage(provider, used_today, today)
        .with_authorization(authorization)
        .with_usage_sink(Arc::new(DbUsageSink {
            db: db.clone(),
            provider_id,
        }));
    Arc::new(runtime)
}

/// 用量落库：每次成功拿到额度后写一行 `ai_usage`。
///
/// 没有它，「当日 40 次」只在内存里，重启就复活；`ai_usage` 表也永远为空。
struct DbUsageSink {
    db: DbClient,
    provider_id: String,
}

impl UsageSink for DbUsageSink {
    fn record(&self, day: &str) {
        let day = day.to_string();
        let provider = self.provider_id.clone();
        let db = self.db.clone();
        let now = adhd_domain::now();
        let result = db.write_tx(move |tx| {
            adhd_store::repo::ai::usage_add_in_tx(tx, &day, &provider, 0, 0, now)
        });
        if let Err(err) = result {
            // 落库失败不影响本次增强，但必须留痕：否则配额会静默退化成内存态。
            tracing::warn!(
                target: "adhd_shell::llm_bootstrap",
                code = %err.code(),
                "ai usage persist failed"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::fixture;
    use std::sync::Mutex;

    /// 环境变量是进程级共享状态：改它的测试必须串行。
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn profile(id: &str) -> LlmProfile {
        LlmProfile {
            id: id.into(),
            name: "测试配置".into(),
            protocol: LlmProtocol::OpenAiCompat,
            base_url: "https://api.example.com/v1".into(),
            model: "m1".into(),
            api_key: "sk-ant-test".into(),
        }
    }

    fn save(f: &crate::test_support::Fixture, profiles: &[LlmProfile], active: Option<&str>) {
        let crypto = f.crypto();
        let profiles = profiles.to_vec();
        let active = active.map(str::to_string);
        f.db()
            .write_tx(move |tx| {
                profile_repo::save_in_tx(
                    tx,
                    &crypto,
                    &profiles,
                    active.as_deref(),
                    adhd_domain::now(),
                )
            })
            .unwrap();
    }

    #[test]
    fn factory_builds_from_active_profile() {
        let f = fixture();
        let factory = SettingsAiFactory { env_fallback: false };
        assert!(factory.build(&f.ctx).is_none(), "无配置时规则模式");

        save(&f, &[profile("p1")], Some("p1"));
        let runtime = factory.build(&f.ctx).expect("启用项可构建");
        assert!(runtime.available());
    }

    #[test]
    fn inactive_or_deleted_profile_stays_in_rule_mode_even_with_env_fallback() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // 即使环境变量齐全，一旦有配置列表但未启用，也必须保持规则模式。
        std::env::set_var(ENV_BASE_URL, "https://env.example.com/v1");
        std::env::set_var(ENV_MODEL, "env-model");
        std::env::set_var(ENV_API_KEY, "sk-ant-test");

        let f = fixture();
        save(&f, &[profile("p1")], None);
        let factory = SettingsAiFactory { env_fallback: true };
        assert!(
            factory.build(&f.ctx).is_none(),
            "有配置列表但未启用时不得回落环境变量"
        );

        // 模拟「启用项指向已删除配置」的历史数据：直接写 KV，绕过 save 校验。
        f.db()
            .write_tx(|tx| {
                tx.execute(
                    "INSERT INTO settings (key, value_plain, value_enc, updated_at) VALUES (?1, ?2, NULL, ?3)",
                    rusqlite::params![
                        profile_repo::keys::LLM_ACTIVE_ID,
                        "deleted-id",
                        adhd_domain::now().to_rfc3339()
                    ],
                )?;
                Ok(())
            })
            .unwrap();
        assert!(
            factory.build(&f.ctx).is_none(),
            "启用项指向已删除配置时必须为 None"
        );

        std::env::remove_var(ENV_BASE_URL);
        std::env::remove_var(ENV_MODEL);
        std::env::remove_var(ENV_API_KEY);
    }

    #[test]
    fn empty_profiles_use_env_fallback_when_enabled() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var(ENV_BASE_URL, "https://env.example.com/v1");
        std::env::set_var(ENV_MODEL, "env-model");
        std::env::set_var(ENV_API_KEY, "sk-ant-test");

        let f = fixture();
        let factory = SettingsAiFactory { env_fallback: true };
        assert!(
            factory.build(&f.ctx).is_some(),
            "配置列表为空时环境变量应生效"
        );
        assert!(
            build_from_env().is_some(),
            "环境变量齐全时应能装配 Provider"
        );
        assert!(
            SettingsAiFactory { env_fallback: false }
                .build(&f.ctx)
                .is_none(),
            "关闭兜底时环境变量不得生效"
        );

        std::env::remove_var(ENV_BASE_URL);
        std::env::remove_var(ENV_MODEL);
        std::env::remove_var(ENV_API_KEY);
    }

    #[test]
    fn build_provider_dispatches_by_protocol_and_rejects_bad_urls() {
        let openai = build_provider(&profile("p1")).unwrap();
        assert_eq!(openai.name(), "openai_compat");

        let mut anthropic = profile("p2");
        anthropic.protocol = LlmProtocol::AnthropicMessages;
        assert_eq!(build_provider(&anthropic).unwrap().name(), "anthropic_messages");

        let mut remote_http = profile("p3");
        remote_http.base_url = "http://api.example.com/v1".into();
        assert!(build_provider(&remote_http).is_err(), "远程明文 http 必须拒绝");
    }
}
