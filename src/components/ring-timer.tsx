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
 * 精密计时环（Chronograph Dial）：外圈 60 刻度虚环 + 单一信号色剩余弧长。
 * 超时用冷静灰蓝（--overtime），暂停用三级墨，绝无红色警示。
 */
export function RingTimer({
  remainingSec,
  plannedSec,
  state,
  size = 240,
  strokeWidth = 7,
  className,
}: RingTimerProps) {
  const center = size / 2;
  const outerTickRadius = size / 2 - 4;
  const radius = size / 2 - 16;
  const circumference = 2 * Math.PI * radius;
  const ratio = plannedSec > 0 ? Math.min(1, Math.max(0, remainingSec / plannedSec)) : 0;
  const offset = circumference * (1 - ratio);
  const color =
    state === "overtime"
      ? "var(--overtime)"
      : state === "paused"
        ? "var(--ink-tertiary)"
        : "var(--action)";

  const ticks = Array.from({ length: 60 }, (_, idx) => {
    const angle = (idx * 6 - 90) * (Math.PI / 180);
    const major = idx % 5 === 0;
    const inner = outerTickRadius - (major ? 6 : 3);
    return {
      idx,
      major,
      x1: center + Math.cos(angle) * inner,
      y1: center + Math.sin(angle) * inner,
      x2: center + Math.cos(angle) * outerTickRadius,
      y2: center + Math.sin(angle) * outerTickRadius,
    };
  });

  const endAngle = (ratio * 360 - 90) * (Math.PI / 180);
  const knobX = center + Math.cos(endAngle) * radius;
  const knobY = center + Math.sin(endAngle) * radius;

  return (
    <svg
      width={size}
      height={size}
      viewBox={`0 0 ${size} ${size}`}
      role="img"
      aria-label="剩余时间环"
      className={className}
    >
      <g aria-hidden>
        {ticks.map((tick) => (
          <line
            key={tick.idx}
            x1={tick.x1}
            y1={tick.y1}
            x2={tick.x2}
            y2={tick.y2}
            stroke="var(--ink-tertiary)"
            strokeOpacity={tick.major ? 0.44 : 0.16}
            strokeWidth={tick.major ? 1.4 : 0.9}
            strokeLinecap="round"
          />
        ))}
      </g>
      <circle
        cx={center}
        cy={center}
        r={radius}
        fill="none"
        stroke="var(--border-strong)"
        strokeOpacity={0.35}
        strokeWidth={strokeWidth}
      />
      <circle
        cx={center}
        cy={center}
        r={radius}
        fill="none"
        stroke={color}
        strokeWidth={strokeWidth}
        strokeLinecap="round"
        strokeDasharray={circumference}
        strokeDashoffset={offset}
        transform={`rotate(-90 ${center} ${center})`}
        style={{
          filter:
            state === "running"
              ? "drop-shadow(0 0 8px color-mix(in srgb, var(--action) 34%, transparent))"
              : undefined,
          transition: "stroke-dashoffset 1000ms linear, stroke 240ms ease, filter 240ms ease",
        }}
        className="ring-progress"
      />
      {ratio > 0.015 && state !== "overtime" ? (
        <circle
          cx={knobX}
          cy={knobY}
          r={strokeWidth * 0.45}
          fill="var(--bg-surface)"
          stroke={color}
          strokeWidth={2}
          style={{ transition: "cx 1000ms linear, cy 1000ms linear, stroke 240ms ease" }}
          aria-hidden
        />
      ) : null}
    </svg>
  );
}
