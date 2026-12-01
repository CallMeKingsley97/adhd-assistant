/**
 * 时间页 mock 口径脚本化验证（TASK-04）。
 *
 * 项目没有前端测试框架，本脚本用 Vite SSR 直接加载真实的
 * `src/lib/mock-transport.ts`（与 `pnpm dev:mock` 同一份模块），
 * 对 `time_overview` 的聚合口径与 `formatDurationSec` 的边界做断言。
 *
 * 它不是 E2E：不渲染 React、不验证视觉；只证明 mock 数据层口径与
 * `crates/adhd-shell/src/routes/time.rs` 的冻结契约一致。
 *
 * 用法：`node scripts/verify-mock-time.mjs`
 * 退出码 0 = 全部通过；1 = 有断言失败（逐条打印）。
 */
import { createServer } from "vite";

const server = await createServer({
  server: { middlewareMode: true },
  appType: "custom",
  logLevel: "error",
});

const failures = [];
let checks = 0;

function check(name, condition, detail = "") {
  checks += 1;
  if (!condition) {
    failures.push(`${name}${detail ? ` — ${detail}` : ""}`);
    console.error(`FAIL ${name}${detail ? ` — ${detail}` : ""}`);
  } else {
    console.log(`ok   ${name}`);
  }
}

function eq(name, actual, expected) {
  check(name, Object.is(actual, expected), `期望 ${expected}，实际 ${actual}`);
}

try {
  const time = await server.ssrLoadModule("/src/lib/time.ts");
  const mock = await server.ssrLoadModule("/src/lib/mock-transport.ts");
  const { createMockTransport, mockPreset, mockPrimaryTaskId } = mock;
  const { localDateString, dateOffsetString, formatDurationSec, parseLocalDate } = time;

  const transport = createMockTransport();
  const today = localDateString();
  const daysAgo = (n) => dateOffsetString(-n);

  const overview = (from, to) =>
    transport.invoke("time_overview", { range: { from, to } });

  const expectError = async (name, promise, code) => {
    try {
      await promise;
      check(name, false, `应当抛出 ${code}，实际成功返回`);
    } catch (error) {
      check(name, error && error.code === code, `期望 ${code}，实际 ${error?.code}`);
    }
  };

  const assertInvariant = (label, result) => {
    const sumDays = result.days.reduce((sum, day) => sum + day.totalActualSec, 0);
    const sumTasks = result.taskTotals.reduce((sum, total) => sum + total.actualSec, 0);
    eq(`${label} 不变量 Σdays == total`, sumDays, result.totalActualSec);
    eq(`${label} 不变量 ΣtaskTotals == total`, sumTasks, result.totalActualSec);
  };

  const assertDaysShape = (label, result, expectedDays) => {
    eq(`${label} days 长度 = 区间天数`, result.days.length, expectedDays);
    const dates = result.days.map((day) => day.date);
    const sortedDesc = [...dates].sort().reverse();
    check(`${label} days 倒序（今天在前）`, dates.join() === sortedDesc.join(), dates.join());
    for (const day of result.days) {
      const sorted = [...day.sessions].sort(
        (a, b) => Date.parse(a.displayStartAt) - Date.parse(b.displayStartAt),
      );
      check(
        `${label} ${day.date} sessions 按 displayStartAt 升序`,
        day.sessions.every((session, index) => session.id === sorted[index].id),
      );
      const daySum = day.sessions.reduce((sum, session) => sum + session.actualSec, 0);
      eq(`${label} ${day.date} totalActualSec == Σsessions`, day.totalActualSec, daySum);
    }
  };

  // ── 1. 契约边界：范围校验 ────────────────────────────────────────────
  await expectError("from > to 返回 E001", overview(today, daysAgo(1)), "E001");
  await expectError("367 天跨度返回 E001", overview(daysAgo(367), today), "E001");
  const exactly366 = await overview(daysAgo(366), today);
  check("366 天跨度通过", Array.isArray(exactly366.days), String(exactly366));
  eq("366 天跨度 days 长度", exactly366.days.length, 367);
  const sameDay = await overview(today, today);
  eq("同日范围 days 长度 = 1", sameDay.days.length, 1);
  eq("同日范围回显 range.from", sameDay.range.from, today);

  // ── 2. 默认预置：近 7 天不变量、每天至少 1 段 ────────────────────────
  mockPreset("default");
  const default7 = await overview(daysAgo(6), today);
  assertDaysShape("default 近7天", default7, 7);
  assertInvariant("default 近7天", default7);
  check(
    "default 近7天每天至少 1 段历史会话",
    default7.days.every((day) => day.sessions.length >= 1),
    default7.days.map((day) => day.sessions.length).join(","),
  );
  check(
    "default 近7天 total > 0",
    default7.totalActualSec > 0,
    String(default7.totalActualSec),
  );
  const allFinished = default7.days.flatMap((day) => day.sessions);
  check(
    "default 预置只含 finished 会话",
    allFinished.every((session) => session.state === "finished"),
    allFinished.map((session) => session.state).join(","),
  );
  check(
    "finished 会话带 endedAt",
    allFinished.every((session) => typeof session.endedAt === "string"),
  );
  check(
    "finished 会话 actualSec > 0（0 秒完成被跳过）",
    allFinished.every((session) => session.actualSec > 0),
  );
  eq("default 预置无 activeSessionId", default7.activeSessionId ?? null, null);

  const default30 = await overview(daysAgo(29), today);
  assertDaysShape("default 近30天", default30, 30);
  assertInvariant("default 近30天", default30);
  check(
    "近30天 total >= 近7天 total（子集单调）",
    default30.totalActualSec >= default7.totalActualSec,
  );

  // 未来范围：完整空日，total = 0，无 activeSessionId
  const future = await overview(dateOffsetString(1), dateOffsetString(3));
  eq("未来范围 days 长度 = 3", future.days.length, 3);
  eq("未来范围 total = 0", future.totalActualSec, 0);
  check(
    "未来范围全部为空日",
    future.days.every((day) => day.totalActualSec === 0 && day.sessions.length === 0),
  );
  eq("未来范围 taskTotals 为空", future.taskTotals.length, 0);
  eq("未来范围无 activeSessionId", future.activeSessionId ?? null, null);

  // ── 3. empty 预置：全空 ─────────────────────────────────────────────
  mockPreset("empty");
  const empty = await overview(daysAgo(6), today);
  eq("empty 预置 days 长度 = 7", empty.days.length, 7);
  eq("empty 预置 total = 0", empty.totalActualSec, 0);
  check(
    "empty 预置全部为空日",
    empty.days.every((day) => day.sessions.length === 0),
  );
  eq("empty 预置 taskTotals 为空", empty.taskTotals.length, 0);

  // ── 4. time-active 预置：进行中会话 ─────────────────────────────────
  mockPreset("time-active");
  const active = await overview(today, today);
  assertInvariant("time-active 今天", active);
  check("time-active 有 activeSessionId", typeof active.activeSessionId === "string");
  const activeSessions = active.days.flatMap((day) => day.sessions);
  const running = activeSessions.find((session) => session.id === active.activeSessionId);
  check("activeSessionId 指向的会话存在", Boolean(running));
  eq("activeSessionId 会话 state = running", running?.state, "running");
  check(
    "进行中会话缺省 endedAt 字段",
    running !== undefined && !("endedAt" in running),
    JSON.stringify(running),
  );
  check(
    "进行中会话 actualSec > 0",
    running !== undefined && running.actualSec > 0,
    String(running?.actualSec),
  );
  const activeEndMs = Date.parse(running?.displayEndAt ?? "");
  check(
    "进行中会话 displayEndAt 锚定查询时刻（±5s）",
    !Number.isNaN(activeEndMs) && Math.abs(activeEndMs - Date.now()) <= 5_000,
    running?.displayEndAt,
  );
  const activeHistory = await overview(daysAgo(6), today);
  assertInvariant("time-active 近7天", activeHistory);
  check(
    "time-active 近7天每天至少 1 段（含今天的历史段）",
    activeHistory.days.every((day) => day.sessions.length >= 1),
    activeHistory.days.map((day) => day.sessions.length).join(","),
  );

  // ── 5. paused 预置：块冻结在 startedAt + actualSec ──────────────────
  mockPreset("timer-paused");
  const paused = await overview(today, today);
  const pausedSession = paused.days.flatMap((day) => day.sessions).find((s) => s.state === "paused");
  check("timer-paused 预置出现 paused 会话", Boolean(pausedSession));
  if (pausedSession) {
    const expectedEnd =
      Date.parse(pausedSession.startedAt) + pausedSession.actualSec * 1000;
    eq(
      "paused 会话 displayEndAt = startedAt + actualSec（冻结）",
      Date.parse(pausedSession.displayEndAt),
      expectedEnd,
    );
    // 起点取 max(startedAt, 当日本地 00:00)（跨零点时被裁剪，属契约内的近似几何）。
    const pausedDayStart = parseLocalDate(localDateString()).getTime();
    eq(
      "paused 会话 displayStartAt = max(startedAt, 当日本地 00:00)",
      Date.parse(pausedSession.displayStartAt),
      Math.max(Date.parse(pausedSession.startedAt), pausedDayStart),
    );
    eq("paused 会话计入 activeSessionId", paused.activeSessionId, pausedSession.id);
  }
  assertInvariant("timer-paused 今天", paused);

  // ── 6. 裁剪边界：跨零点会话归属结束日且 clippedStart ────────────────
  // 通过 `pnpm dev:mock` 预置无法直接造跨零点会话，这里用「今天 0 点的历史段」的
  // 派生不变量间接验证：所有块必须单调、不越出当日边界，且 clippedStart 与
  // 「startedAt 早于当日 00:00」严格等价。跨零点的后端契约由 Rust 单测
  // `cross_midnight_session_belongs_to_end_day_and_is_clipped` 覆盖。
  mockPreset("default");
  const week = await overview(daysAgo(6), today);
  for (const day of week.days) {
    const dayStart = Date.parse(`${day.date}T00:00:00`);
    for (const session of day.sessions) {
      const start = Date.parse(session.displayStartAt);
      const end = Date.parse(session.displayEndAt);
      check(
        `块区间单调 ${day.date}/${session.id.slice(0, 8)}`,
        start <= end,
        `${session.displayStartAt}..${session.displayEndAt}`,
      );
      check(
        `块不越出当日 00:00 ${day.date}/${session.id.slice(0, 8)}`,
        start >= dayStart,
        new Date(start).toISOString(),
      );
      eq(
        `clippedStart 与「起点被裁剪」一致 ${day.date}/${session.id.slice(0, 8)}`,
        session.clippedStart,
        Date.parse(session.startedAt) < dayStart,
      );
    }
  }

  // ── 7. 会话生命周期：0 秒完成跳过、结束心跳、任务删除 JOIN 语义 ──────
  mockPreset("timer-starting");
  const ticks = [];
  const unlisten = await transport.listen("session://tick", (payload) => ticks.push(payload));
  const before = await overview(today, today);
  const started = await transport.invoke("session_active");
  check("timer-starting 预置有进行中会话", started !== null);
  // starting 态立即结束：actualSec 为 0，必须不出现在任何 days（与后端 0 秒跳过同口径）。
  await transport.invoke("session_finish", {
    id: started.id,
    outcome: { kind: "partial", note: null },
  });
  const zeroSec = await overview(today, today);
  eq(
    "0 秒完成会话不计入 total（跳过）",
    zeroSec.totalActualSec,
    before.totalActualSec,
  );
  check(
    "0 秒完成会话不出现在任何 days",
    zeroSec.days.every((day) => !day.sessions.some((session) => session.id === started.id)),
  );
  const finishTick = ticks.find((tick) => tick.hasSession === false);
  check("session_finish 补发 hasSession:false 心跳（CR-007）", Boolean(finishTick));
  eq("结束心跳 state = finished", finishTick?.state, "finished");
  eq("结束心跳 sessionId = null", finishTick?.sessionId ?? null, null);
  unlisten();

  // 任务删除：会话仍在内存中，但 JOIN 语义下必须从结果中消失。
  mockPreset("default");
  const beforeDelete = await overview(daysAgo(6), today);
  const taskId = mockPrimaryTaskId();
  const taskSessions = beforeDelete.days
    .flatMap((day) => day.sessions)
    .filter((session) => session.taskId === taskId);
  if (taskSessions.length > 0) {
    await transport.invoke("task_delete", { id: taskId });
    const afterDelete = await overview(daysAgo(6), today);
    check(
      "任务删除后其会话不再返回（JOIN tasks 语义）",
      afterDelete.days.every((day) => day.sessions.every((session) => session.taskId !== taskId)),
    );
    eq(
      "任务删除后 taskTotals 不含该任务",
      afterDelete.taskTotals.some((total) => total.taskId === taskId),
      false,
    );
    eq(
      "任务删除后 total 减少量 = 该任务会话合计",
      beforeDelete.totalActualSec - afterDelete.totalActualSec,
      taskSessions.reduce((sum, session) => sum + session.actualSec, 0),
    );
  } else {
    console.log("（跳过任务删除用例：默认预置最近 7 天无 primary 任务的会话）");
  }

  // ── 8. formatDurationSec 边界 ───────────────────────────────────────
  eq("formatDurationSec(0)", formatDurationSec(0), "不到 1 分钟");
  eq("formatDurationSec(59)", formatDurationSec(59), "不到 1 分钟");
  eq("formatDurationSec(60)", formatDurationSec(60), "1 分钟");
  eq("formatDurationSec(3599)", formatDurationSec(3599), "59 分钟");
  eq("formatDurationSec(3600)", formatDurationSec(3600), "1 小时");
  eq("formatDurationSec(3660)", formatDurationSec(3660), "1 小时 1 分");
  eq("formatDurationSec(7260)", formatDurationSec(7260), "2 小时 1 分");
  eq("formatDurationSec(-5)", formatDurationSec(-5), "不到 1 分钟");
  eq("formatDurationSec(NaN)", formatDurationSec(Number.NaN), "不到 1 分钟");
} finally {
  await server.close();
}

console.log(`\n${checks - failures.length}/${checks} checks passed`);
if (failures.length > 0) {
  console.error(`\n${failures.length} failure(s):`);
  for (const failure of failures) console.error(` - ${failure}`);
  process.exitCode = 1;
}
