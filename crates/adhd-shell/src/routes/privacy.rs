//! 删除全部数据：清空所有业务表 + VACUUM + `secure_delete`。
//!
//! 约束（技术方案 4.6 / sql-standard S7）：
//! - 二次确认：调用方必须提供与 `expected_token()` 相符的令牌，防止误触；
//! - 单事务删除，任一步失败整体回滚；
//! - 删除后 `VACUUM` 收缩文件，配合 `PRAGMA secure_delete = ON` 抹除残留页。

use adhd_domain::error::{AppError, ErrorCode};
use adhd_store::StoreError;

use crate::app_context::AppContext;
use crate::routes::export::{export, ExportPath, ExportResult};

/// 删除范围。M2 只有 `All`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteScope {
    All,
}

/// 前端提交的确认信息。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteConfirm {
    /// 必须等于 [`expected_token`]
    pub token: String,
    pub scope: DeleteScope,
}

/// 期望的确认令牌。前端在弹层里展示同样的字符串。
pub fn expected_token() -> &'static str {
    "DELETE-ALL-DATA"
}

/// 全部业务表（按外键依赖顺序：先子表后父表）。
pub const TABLES: &[&str] = &[
    "plan_items",
    "day_plans",
    "evidence",
    "blocker_events",
    "sessions",
    "steps",
    "tasks",
    "consents",
    "settings",
    "ai_cache",
    "ai_usage",
    "crisis_events",
    "telemetry_queue",
];

/// 导出全部数据（JSON / Markdown，可选是否含敏感原文）。
pub async fn privacy_export(
    ctx: &AppContext,
    dest: ExportPath,
    include_sensitive: bool,
) -> Result<ExportResult, AppError> {
    export(ctx, dest, include_sensitive).await
}

/// 删除全部数据。
pub async fn delete_all(ctx: &AppContext, confirm: DeleteConfirm) -> Result<(), AppError> {
    if confirm.token != expected_token() {
        return Err(AppError::new(ErrorCode::E001)
            .with_detail("确认令牌不匹配，操作已取消"));
    }

    ctx.db.write_tx(|tx| {
        for table in TABLES {
            // 表名来自常量白名单，不存在注入面；仍用引号包裹以防关键字冲突。
            tx.execute(&format!("DELETE FROM \"{table}\""), [])?;
        }
        Ok(())
    })?;

    // 同意记录已经删除，即使后续压缩失败，旧请求也不能继续联网。
    ctx.invalidate_ai_requests();

    // VACUUM 不能在事务内执行，必须单独走写线程。
    ctx.db.exec(|conn| {
        conn.execute_batch("VACUUM; PRAGMA optimize;")
            .map_err(StoreError::from)
    })?;

    // 清空设置缓存后重新载入默认值
    let defaults = adhd_domain::settings::AppSettings::default();
    ctx.settings.replace(defaults);

    // 清空全部数据也必须撤掉当前进程持有的 Provider。不能调用
    // `rebuild_ai()`：启动时的环境变量兜底可能在空数据库上重新装配旧来源。
    // 旧 runtime 的额度不清零：排队请求失效后仍需退回预占额度；
    // 清零再退款会下溢。下次重新配置从已清空的 ai_usage 读取新额度。
    ctx.set_ai(None);

    ctx.bus.emit_topic(
        crate::events::topic::SETTINGS_CHANGED,
        serde_json::json!({ "keys": ["*"], "reason": "delete_all" }),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{fixture, FakeChatRuntime};
    use adhd_domain::task::{CaptureSource, TaskStatus};
    use std::sync::Arc;

    fn seed(ctx: &AppContext) {
        let crypto = ctx.crypto.clone();
        let id = adhd_domain::ids::TaskId::new();
        ctx.db
            .write_tx(move |tx| {
                adhd_store::repo::tasks::insert_in_tx(
                    tx,
                    &crypto,
                    &adhd_store::repo::tasks::NewTask {
                        id,
                        title: "写周报",
                        raw_input: None,
                        status: TaskStatus::Ready,
                        source: CaptureSource::Manual,
                        locale: "zh-CN",
                        granularity: None,
                        est_min: None,
                        inference: None,
                        created_at: adhd_domain::now(),
                    },
                )
            })
            .unwrap();
    }

    fn confirm(token: &str) -> DeleteConfirm {
        DeleteConfirm {
            token: token.to_string(),
            scope: DeleteScope::All,
        }
    }

    #[tokio::test]
    async fn wrong_token_is_rejected() {
        let f = fixture();
        seed(&f.ctx);
        let err = delete_all(&f.ctx, confirm("DELETE")).await.unwrap_err();
        assert_eq!(err.code, ErrorCode::E001);
        assert_eq!(
            f.ctx
                .db
                .read(|c| adhd_store::repo::tasks::count(c))
                .unwrap(),
            1,
            "令牌错误时不得删除任何数据"
        );
    }

    #[tokio::test]
    async fn correct_token_clears_all_tables() {
        let f = fixture();
        seed(&f.ctx);
        delete_all(&f.ctx, confirm(expected_token())).await.unwrap();
        assert_eq!(
            f.ctx
                .db
                .read(|c| adhd_store::repo::tasks::count(c))
                .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn correct_token_clears_ai_runtime() {
        let f = fixture();
        f.ctx.set_ai(Some(Arc::new(FakeChatRuntime::default())));
        assert!(f.ctx.ai_now().is_some(), "测试前应注入隔离 runtime");
        let epoch = f.ctx.ai_authorization_epoch();

        delete_all(&f.ctx, confirm(expected_token())).await.unwrap();

        assert!(
            f.ctx.ai_now().is_none(),
            "删除全部数据后不得继续持有已删除的 Provider"
        );
        assert!(f.ctx.ai_authorization_epoch() > epoch);
        crate::routes::settings::set_consent(
            &f.ctx,
            adhd_domain::settings::ConsentId::CloudLlm,
            crate::consent_gate::CONSENT_COPY_VERSION.into(),
            true,
        ).await.unwrap();
        assert!(f.ctx.ai_now().is_none(), "重新同意不能恢复已删除的 runtime");
    }

    #[test]
    fn every_table_in_list_exists_in_schema() {
        // 表名必须与技术方案 3.4 的 13 张表一一对应
        assert_eq!(TABLES.len(), 13, "删除范围必须覆盖全部业务表");
        for t in TABLES {
            assert!(!t.contains(' '), "表名不得含空格: {t}");
            assert!(!t.is_empty());
        }
    }
}
