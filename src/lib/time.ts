/** 时间与墙钟工具：只做纯函数，便于单测。 */

export function parseTs(iso: string): number {
  const ms = Date.parse(iso);
  return Number.isNaN(ms) ? Date.now() : ms;
}

export function nowIso(): string {
  return new Date().toISOString();
}

function pad2(value: number): string {
  return String(value).padStart(2, "0");
}

/** 24 小时制 HH:MM。 */
export function formatClock(date: Date): string {
  return `${pad2(date.getHours())}:${pad2(date.getMinutes())}`;
}

/** 绝对结束时间；跨午夜时附带 +1d 标记。 */
export function formatEndTime(
  startedAt: string,
  plannedSec: number,
): { time: string; crossesDay: boolean } {
  const start = new Date(parseTs(startedAt));
  const end = new Date(start.getTime() + Math.max(0, plannedSec) * 1000);
  const crossesDay =
    end.getFullYear() !== start.getFullYear() ||
    end.getMonth() !== start.getMonth() ||
    end.getDate() !== start.getDate();
  return { time: formatClock(end), crossesDay };
}

/** 剩余时间：<60 分钟为 mm:ss；≥60 分钟为 h:mm。 */
export function formatRemaining(totalSec: number): string {
  const total = Math.max(0, Math.floor(totalSec));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  if (hours > 0) return `${hours}:${pad2(minutes)}`;
  return `${pad2(minutes)}:${pad2(seconds)}`;
}

/** 超时时间：+mm:ss（≥60 分钟为 +h:mm）。 */
export function formatOvertime(totalSec: number): string {
  return `+${formatRemaining(totalSec)}`;
}

/** 会话已进行的秒数（不含暂停在真实后端中由 tick 校正）。 */
export function elapsedSecOf(startedAt: string, now = Date.now()): number {
  return Math.max(0, Math.floor((now - parseTs(startedAt)) / 1000));
}

export function remainingSecOf(startedAt: string, plannedSec: number, now = Date.now()): number {
  return Math.max(0, plannedSec - elapsedSecOf(startedAt, now));
}

export function overtimeSecOf(startedAt: string, plannedSec: number, now = Date.now()): number {
  return Math.max(0, elapsedSecOf(startedAt, now) - plannedSec);
}

export function localDateString(date = new Date()): string {
  const year = date.getFullYear();
  const month = pad2(date.getMonth() + 1);
  const day = pad2(date.getDate());
  return `${year}-${month}-${day}`;
}

export function dateOffsetString(days: number, from = new Date()): string {
  const date = new Date(from);
  date.setDate(date.getDate() + days);
  return localDateString(date);
}

export function parseLocalDate(dateString: string): Date {
  const [year, month, day] = dateString.split("-").map((part) => Number(part));
  return new Date(year ?? 1970, (month ?? 1) - 1, day ?? 1);
}

export function formatMonthDay(date = new Date()): string {
  return `${date.getMonth() + 1}月${date.getDate()}日`;
}

export function formatShortDate(dateString: string): string {
  const date = parseLocalDate(dateString);
  return `${pad2(date.getMonth() + 1)}-${pad2(date.getDate())}`;
}

export function formatDayLabel(dateString: string): string {
  const today = localDateString();
  const yesterday = dateOffsetString(-1);
  if (dateString === today) return "今天";
  if (dateString === yesterday) return "昨天";
  return formatShortDate(dateString);
}

export function formatTimeOfDay(iso: string): string {
  return formatClock(new Date(parseTs(iso)));
}

export function weekdayLabel(date = new Date()): string {
  return ["周日", "周一", "周二", "周三", "周四", "周五", "周六"][date.getDay()] ?? "";
}

/**
 * 专注时长（秒）→ 温和的时长句子。
 * 不到 1 分钟 / N 分钟 / N 小时 M 分（M 为 0 时省略「M 分」）。
 */
export function formatDurationSec(sec: number): string {
  const total = Math.max(0, Math.floor(Number.isFinite(sec) ? sec : 0));
  if (total < 60) return "不到 1 分钟";
  if (total < 3600) return `${Math.floor(total / 60)} 分钟`;
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  return minutes === 0 ? `${hours} 小时` : `${hours} 小时 ${minutes} 分`;
}
