import type { SessionState } from "../lib/ipc";

export interface RingTimerProps {
  remainingSec: number;
  plannedSec: number;
  state: SessionState;
  size?: number;
  strokeWidth?: number;
  className?: string;
}

/**
 * 收缩环：剩余比例 = 圆环剩余弧长，1Hz 线性过渡。
 * 超时用灰蓝（--overtime），暂停用三级墨，绝无警示色。
 */
export function RingTimer({
  remainingSec,
  plannedSec,
  state,
  size = 232,
  strokeWidth = 10,
  className,
}: RingTimerProps) {
  const radius = (size - strokeWidth) / 2;
  const circumference = 2 * Math.PI * radius;
  const ratio = plannedSec > 0 ? Math.min(1, Math.max(0, remainingSec / plannedSec)) : 0;
  const offset = circumference * (1 - ratio);
  const color =
    state === "overtime"
      ? "var(--overtime)"
      : state === "paused"
        ? "var(--ink-tertiary)"
        : "var(--time)";

  return (
    <svg
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
      role="img"
      aria-label="剩余时间环"
      className={className}
    >
      <circle
        cx={size / 2}
        cy={size / 2}
        r={radius}
        fill="none"
        stroke="var(--border)"
        strokeOpacity={0.65}
        strokeWidth={strokeWidth}
      />
      <circle
        cx={size / 2}
        cy={size / 2}
        r={radius}
        fill="none"
        stroke={color}
        strokeWidth={strokeWidth}
        strokeLinecap="round"
        strokeDasharray={circumference}
        strokeDashoffset={offset}
        transform={`rotate(-90 ${size / 2} ${size / 2})`}
        style={{
          filter: state === "running" ? "drop-shadow(0 0 8px color-mix(in srgb, var(--time) 28%, transparent))" : undefined,
          transition: "stroke-dashoffset 1000ms linear, stroke 260ms ease, filter 260ms ease",
        }}
        className="ring-progress"
      />
    </svg>
  );
}
