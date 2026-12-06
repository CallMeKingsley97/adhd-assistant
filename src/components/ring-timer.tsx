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
  const center = size / 2;
  const radius = (size - strokeWidth) / 2 - 4;
  const tickOuter = radius - strokeWidth / 2 - 5;
  const circumference = 2 * Math.PI * radius;
  const ratio = plannedSec > 0 ? Math.min(1, Math.max(0, remainingSec / plannedSec)) : 0;
  const offset = circumference * (1 - ratio);
  const color =
    state === "overtime"
      ? "var(--overtime)"
      : state === "paused"
        ? "var(--ink-tertiary)"
        : "var(--time)";

  const ticks = Array.from({ length: 60 }, (_, idx) => {
    const angle = (idx * 6 - 90) * (Math.PI / 180);
    const major = idx % 5 === 0;
    const inner = tickOuter - (major ? 6 : 3);
    return {
      idx,
      major,
      x1: center + Math.cos(angle) * inner,
      y1: center + Math.sin(angle) * inner,
      x2: center + Math.cos(angle) * tickOuter,
      y2: center + Math.sin(angle) * tickOuter,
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
      <circle
        cx={center}
        cy={center}
        r={radius}
        fill="none"
        stroke="var(--border)"
        strokeOpacity={0.5}
        strokeWidth={strokeWidth}
      />
      <g aria-hidden>
        {ticks.map((t) => (
          <line
            key={t.idx}
            x1={t.x1}
            y1={t.y1}
            x2={t.x2}
            y2={t.y2}
            stroke="var(--ink-tertiary)"
            strokeOpacity={t.major ? 0.36 : 0.14}
            strokeWidth={t.major ? 1.5 : 1}
            strokeLinecap="round"
          />
        ))}
      </g>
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
          filter: state === "running" ? "drop-shadow(0 0 10px color-mix(in srgb, var(--time) 32%, transparent))" : undefined,
          transition: "stroke-dashoffset 1000ms linear, stroke 260ms ease, filter 260ms ease",
        }}
        className="ring-progress"
      />
      {ratio > 0.015 && state !== "overtime" ? (
        <circle
          cx={knobX}
          cy={knobY}
          r={strokeWidth * 0.32}
          fill="var(--bg-surface)"
          stroke={color}
          strokeWidth={2}
          style={{ transition: "cx 1000ms linear, cy 1000ms linear, stroke 260ms ease" }}
          aria-hidden
        />
      ) : null}
    </svg>
  );
}
