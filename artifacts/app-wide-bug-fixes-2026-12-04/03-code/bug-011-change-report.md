---
task_id: APP-WIDE-BUG-FIXES-2026-12-04
stage: TASK-03
author: 开发工程师
date: 2026-12-04
run_mode: manual
---

# BUG-011 修改报告

已修复“导出全部”遗漏一年以前与未来时间戳证据的问题。新增导出专用全量证据查询，删除导出收集路径中最近 365 天的日期窗口；JSON 与 Markdown 使用同一完整数据包。实际应用只有这两种格式，设计计划中的 CSV 为调研误记，本项没有新增格式。

## 变更文件与方案映射

| 文件 | 修改 |
|---|---|
| `crates/adhd-store/src/repo/evidence.rs` | 新增 `list_all`，复用显式 `COLUMNS` 与既有备注解密策略，按 `occurred_at DESC, id DESC` 稳定排序，不含日期 WHERE 或 LIMIT。新增空库、全时间范围、205 条记录、相同时间戳排序及普通查询限制回归。 |
| `crates/adhd-shell/src/routes/export.rs` | `collect` 移除最近 365 天的 DateRange，改读 `evidence::list_all`。保留原有 `include_sensitive` 过滤；新增 JSON/Markdown × 敏感开关的全量与空库文件验证。 |

普通账本 `list_range`、`list_day`、有范围的 `list_range_all` 等查询保留日期和各自条数限制。敏感开关关闭时，任务原文不读取，证据备注即使沿用查询解密策略也在 ExportEvidence 构造时移除，序列化与 Markdown 渲染均不输出。

## Acceptance 验证结果

| 验收项 | 结果 | 实际证据 |
|---|---|---|
| 全时间范围证据，无日期窗口 | PASS | 仓储和导出 fixture 均含 800 天前、当前测试日期、未来 500 天的记录；结果时间戳与输入完全一致。 |
| 超过 200 条完整导出 | PASS | 插入 205 条证据；仓储全量返回 205 条；JSON 数组与 Markdown 账本条目均为 205，逐条时间戳与期望序列一致。 |
| 稳定时间/id顺序 | PASS | `list_all_includes_every_date_without_limit_and_keeps_stable_order` 对多个相同时间戳按 id 降序逐条比较，验证 `(id, at)` 完整序列。 |
| 普通账本仍保持职责 | PASS | 相同 fixture 中普通 `list_range` 查询当天仍为 200 条；有范围 `list_range_all` 返回当天 203 条，不混入历史或未来。 |
| 两种格式的敏感开关 | PASS | `both_formats_export_all_evidence_dates_and_respect_sensitive_flag` 验证两格式 × false/true 四种组合；关闭时无备注或原文，JSON 相应字段缺省，开启时备注 205 条及任务原文存在。 |
| 空库可导出 | PASS | `both_formats_export_empty_database_with_either_sensitive_flag` 验证两格式 × 两开关四种组合；JSON 空数组与标志正确，Markdown 空状态与敏感提示符合开关。 |
| 无真实数据及平台副作用 | PASS | 内存 fixture、固定测试密钥和可控测试时钟；全部文件写入每个用例的 tempfile 目录。没有读取用户库、Keychain 或启动真实 App。 |

## 实际验证

| 命令 | 结果 |
|---|---|
| `cargo test --offline -p adhd-store repo::evidence::tests` | 5 passed，0 failed；包括既有本地日期及隔离时区回归 |
| `cargo test --offline -p adhd-shell routes::export::tests` | 6 passed，0 failed |
| `cargo check --offline -p adhd-store -p adhd-shell --all-targets` | 通过 |
| `git diff --check` | 通过 |

## 自检与遗留

本轮应用源码只修改白名单中的两个文件；新增报告只在本 TASK-03 的 `03-code/bug-011-change-report.md`。已有其他 bug 修改保持。修改前两个源文件快照位于 `/tmp/adhd-bug011-baseline`，没有执行包级 fmt、联网、依赖安装、提交或 workflow-state/lock 写回。

API 文档无需变化：既有导出命令、JSON/Markdown 格式与敏感开关契约保持，证据范围修正为承诺的全部。全量查询沿用已有个人数据导出的内存收集方式，无本 bug 遗留事项。

TASK-03 完成，交回主线程独立复核；不进入 BUG-012。
