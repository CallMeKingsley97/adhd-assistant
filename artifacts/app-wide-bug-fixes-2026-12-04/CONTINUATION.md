# 持续修复交接卡

用户授权：按已审查 24 项 BUG-001 至 BUG-024，优先 P0 再 P1，逐个修复、验证；所有“继续”均延续全部目标。不能只修一项就 final/要求继续。用户允许上下文过长时自动压缩。无需重复范围确认，勿提交/发布、勿操作真实用户数据/Keychain/云端。

当前：BUG-001～005 完成，BUG-006 TASK-03 实现中；fresh-context worker `/root/fix006` 已派发。此前 `/root/remaining_backend_runner` stream断开且未写BUG006源码，勿重复前项。`/root/sequential_reviewer` 已完成005，后续可 followup逐项复核；主线协调唯一workflow-state。

原始bug报告：`artifacts/app-wide-bug-review-2026-12-04/03-code/bug-review-report.md`（24项，P0=5，P1=19）。后续005–024方案：`02-design/remaining-fix-plan.md`。每项文档用 `03-code/bug-NNN-change-report.md`、`bug-NNN-review-report.md`、`04-e2e/bug-NNN-test-report.md`，不要覆盖generic文档或历史。

状态辅助：`python3 artifacts/app-wide-bug-fixes-2026-12-04/update_state.py BUG-NNN STAGE STATUS --report RELPATH --note ...`；每阶段先读state，子agent不写state。helper保留`bug_fixes`历史并同步fix-progress。旧001～003在decisions记录完成，helper历史尚未回填，progress已completed。

已完成源码：
- 001 `adhd-store/crypto.rs`：Ephemeral统一encrypt拒绝E005，10crypto测试。
- 002 `intelligence/rules/crisis.rs`：educational_context安全UTF8窗口，19crisis测试。
- 003 `shell/routes/privacy.rs`：delete成功清AI slot，不rebuild env fallback。
- 004 `shell/app_context.rs,ai_runtime.rs,llm_bootstrap.rs,routes/{capture,breakdown,plan_chat,settings,privacy}.rs`：授权epoch+每次provider实际poll的短mutex准入与invalidate同步；锁不跨await，首poll后锁外UsageSink；未准入refund，已准入不refund；删除不reset旧runtime用量避免下溢。首review FAILED P0TOCTOU，修正版PASSED，21ai_runtime、188shell通过。已有HTTP无法追回但结果拒收。
- 005 `intelligence/llm/sanitize.rs`：完整ASCII数字串+可选Xx判断15/18位、数字邻接，完整fragments，11sanitize通过。

目前累计11个tracked源码差异，均授权。尚未git提交。严禁包级cargo fmt，它会格式化大量既有非白名单文件；BUG002曾误format10个非白名单intelligence文件，已按确认基线恢复，保留crisis。后续只格式化自己的关键片段，不回滚他人改动。

BUG006方案：finish Completed同事务complete step，剩余未完成0→taskDone，否则Ready；无step→Done。其他finish不complete。plans.get/list_all JOIN status派生done/count。route广播实际status+引用计划全payload，mock契约一致。更新旧测试预期、保留幂等/rollback。worker先实现，root再独立review/TASK04，随后007日期边界。

不要在完成006后停止。剩余：007本地日evidence查询；008独立paused_at追加migration0002；009Starting取消零时长零evidence；010checkpoint追加migration0003且启动调度前freeze；011export全量；01245分钟notify；013共享monotonic session锚（不能wall差分），014有意义足量规则steps；015capture reset；016保留完整plan旧项；017状态分页+id水合；018原子卡点会话衔接；019remaining ETA；020clear数据generation+旧promise拒收；021calendar本地午夜/focus刷新；022mock同步BreakdownStart；023全部窗settings订阅；024服务端候选same排序与selected权威水合。

库测试全部隔离，existing node_modules/target可用。Rust常用`cargo test -p ... --locked --offline`、check --all-targets；shell188目前通过，不必无原因反复全量。前端typecheck/lint/build及existing src/dev/verify-mock-time.mjs、verify-close-to-tray.mjs可用（Vite SSR mock，非GUI/E2E）；现代前端技能先读/查询modern-web-guidance，技能已在先前review查询。

工具流断开不代表任务完成。检查落盘/差异后用followup或fresh-context spawn继续；fresh-context prompt短且精确，勿fork全庞大历史。不无谓频繁poll，做必要工作；每60秒 commentary报告实质进展。最终只有24项全部闭环+全局必要check+总结/知识产物后交付；剩余真机限制如实写，不能夸测试。

最终整体回归需特别核对BUG005：原正则\d支持Unicode十进制数字，新ASCII候选可能使全角证件格式退化；这是新增兼容风险，应在交付前增加合成全角数字回归并保持Unicode数字遮蔽，不能只覆盖ASCII。尚未更改代码，避免与当前逐项实现并行。

最新进度：001–009均完成。009正式tester已写报告；当前005兼容补核（ASCII候选对原Unicode\d回归）只读中，之后010实现。08追加0002已落盘；09cancel_starting_in_tx供010复用且normalFinish ended_at改权威now。下一项010必须在bootstrap调度前同步冻结，checkpoint仅储累计快照不改当前段actual_sec；未做真实用户数据库操作。

最新：001–012完成（005Unicode回归已修，sanitize16pass）。013实现+独立review PASSED，TASK04 validator运行中；13新增SessionOps/migration0004checkpoint段owner、wall/mono拆分、TimerView权威grace+session.store错ID/迟到Startingguard。接下来014有意义规则steps，015–024前端顺序。013旧finishedIDidle事件留018，ETA留019。不要final退出，需持续全部24项。

最新进度：001–016闭环。017review FAILED P1 CR01701（pending缺失ensure→refreshempty→oldgetready复活），frontend_runner正回修。018session-switch-design已准备，后续018rawmutex txn+expectedActiveId、idle/newIDhydrate/oldfinishguard/跨窗plannedactualtick联动必须做；随后019ETA，020data世代，021calendar，022mockbreakdown，023settings监听，024权威candidates。状态helper和报告均按编号用独立文件。全24目标不得因context长停止或final。

最新：001–017闭环（017P1ref竞态已回修21cases）。018core已落，shellsession25/front17/publicmock7pass，workerfix018收尾，等待report/review/test；19后frontendrunner可接ETA、20data设计独立文档、21calendar、22mock、23appearance、24authoritative候选。全部24目标持续，不发进度final。
