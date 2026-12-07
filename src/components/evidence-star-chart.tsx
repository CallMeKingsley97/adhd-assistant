import { useEffect, useMemo, useRef, useState, type MouseEvent } from "react";

import { EVIDENCE_META } from "../lib/domain";
import type { EvidenceEvent, EvidenceKind } from "../lib/ipc";
import { playTactileClick, resolveSignalHex } from "../lib/sensory";
import { formatDayLabel, formatTimeOfDay, localDateString } from "../lib/time";
import { Card } from "./ui/card";

export interface EvidenceStarChartProps {
  events: EvidenceEvent[];
  taskTitleOf: (taskId?: string | null) => string | null;
}

interface StarNode {
  event: EvidenceEvent;
  x: number;
  y: number;
  dayLabel: string;
}

function symbolOf(kind: EvidenceKind): string {
  if (kind === "session_completed") return "●";
  if (kind === "partial_progress" || kind === "captured_thought") return "◐";
  return "○";
}

/** 行动星图：单色天文台坐标图，将近 7 天真实证据映射为可交互光点。 */
export function EvidenceStarChart({ events, taskTitleOf }: EvidenceStarChartProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);

  // 按时间正序取最近 14 条，映射到 [0.10..0.90] 横轴与均衡纵轴坐标
  const nodes = useMemo<StarNode[]>(() => {
    const ordered = [...events]
      .sort((a, b) => Date.parse(a.at) - Date.parse(b.at))
      .slice(-14);
    const total = ordered.length;
    return ordered.map((event, idx) => {
      const x = total === 1 ? 0.5 : 0.1 + (0.8 * idx) / (total - 1);
      // 用事件 id 的稳定哈希 + 类型权重生成错落有致的坐标，不闪烁不随机漂移
      let hash = 0;
      for (let i = 0; i < event.id.length; i += 1) {
        hash = (hash * 31 + event.id.charCodeAt(i)) % 997;
      }
      const baseY =
        event.kind === "session_completed"
          ? 0.28
          : event.kind === "partial_progress" || event.kind === "captured_thought"
            ? 0.48
            : 0.64;
      const jitter = ((hash % 100) / 100 - 0.5) * 0.22;
      const y = Math.min(0.8, Math.max(0.2, baseY + jitter));
      const dayKey = localDateString(new Date(event.at));
      return {
        event,
        x,
        y,
        dayLabel: formatDayLabel(dayKey),
      };
    });
  }, [events]);

  const activeNode = useMemo(() => {
    if (nodes.length === 0) return null;
    return nodes.find((node) => node.event.id === selectedId) ?? nodes[nodes.length - 1] ?? null;
  }, [nodes, selectedId]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return undefined;
    const ctx = canvas.getContext("2d");
    if (!ctx) return undefined;

    function draw(): void {
      const node = canvasRef.current;
      if (!node || !ctx) return;
      const rect = node.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      node.width = Math.floor(rect.width * dpr);
      node.height = Math.floor(rect.height * dpr);
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

      const w = rect.width;
      const h = rect.height;
      ctx.clearRect(0, 0, w, h);

      const isDark = document.documentElement.dataset.theme === "dark";
      const ink = isDark ? "#fafafa" : "#09090b";
      const surface = isDark ? "#111114" : "#ffffff";
      const gridColor = isDark ? "rgba(255,255,255,0.05)" : "rgba(9,9,11,0.06)";
      const lineColor = isDark ? "rgba(255,255,255,0.22)" : "rgba(9,9,11,0.18)";
      const labelColor = isDark ? "rgba(250,250,250,0.68)" : "rgba(9,9,11,0.68)";
      const sig = resolveSignalHex();

      // 精密网格坐标线
      ctx.strokeStyle = gridColor;
      ctx.lineWidth = 1;
      for (let gx = 1; gx < 6; gx += 1) {
        ctx.beginPath();
        ctx.moveTo((w / 6) * gx, 0);
        ctx.lineTo((w / 6) * gx, h);
        ctx.stroke();
      }
      for (let gy = 1; gy < 4; gy += 1) {
        ctx.beginPath();
        ctx.moveTo(0, (h / 4) * gy);
        ctx.lineTo(w, (h / 4) * gy);
        ctx.stroke();
      }

      if (nodes.length === 0) return;

      // 轨迹虚线
      ctx.beginPath();
      nodes.forEach((star, idx) => {
        const px = star.x * w;
        const py = star.y * h;
        if (idx === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      });
      ctx.strokeStyle = lineColor;
      ctx.lineWidth = 1.2;
      ctx.setLineDash([3, 4]);
      ctx.stroke();
      ctx.setLineDash([]);

      // 星点
      for (const star of nodes) {
        const px = star.x * w;
        const py = star.y * h;
        const isSel = activeNode?.event.id === star.event.id;
        const isBreakthrough = star.event.kind === "session_completed";
        const isHollow =
          star.event.kind === "stopped_here" || star.event.kind === "self_care_action";
        const col = isBreakthrough ? sig : ink;

        if (isSel) {
          ctx.beginPath();
          ctx.arc(px, py, 15, 0, Math.PI * 2);
          ctx.strokeStyle = col;
          ctx.globalAlpha = 0.45;
          ctx.lineWidth = 1.25;
          ctx.stroke();
          ctx.globalAlpha = 1;
        }

        ctx.beginPath();
        ctx.arc(px, py, isSel ? 7 : 5, 0, Math.PI * 2);
        if (isHollow) {
          ctx.fillStyle = surface;
          ctx.fill();
          ctx.strokeStyle = ink;
          ctx.lineWidth = 1.6;
          ctx.stroke();
        } else {
          ctx.fillStyle = col;
          ctx.fill();
        }

        if (isSel || nodes.length <= 7) {
          ctx.fillStyle = labelColor;
          ctx.font = "11px ui-monospace, SFMono-Regular, Menlo, monospace";
          ctx.textAlign = "center";
          ctx.fillText(star.dayLabel, px, py + 21);
        }
      }
    }

    draw();
    window.addEventListener("resize", draw);
    const observer = new MutationObserver(draw);
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme", "data-accent", "data-contrast"],
    });
    return () => {
      window.removeEventListener("resize", draw);
      observer.disconnect();
    };
  }, [nodes, activeNode]);

  function onCanvasClick(event: MouseEvent<HTMLCanvasElement>): void {
    const canvas = canvasRef.current;
    if (!canvas || nodes.length === 0) return;
    const rect = canvas.getBoundingClientRect();
    const mx = event.clientX - rect.left;
    const my = event.clientY - rect.top;
    let best: StarNode | null = null;
    let bestDist = 34;
    for (const star of nodes) {
      const dist = Math.hypot(star.x * rect.width - mx, star.y * rect.height - my);
      if (dist < bestDist) {
        bestDist = dist;
        best = star;
      }
    }
    if (best) {
      playTactileClick(680);
      setSelectedId(best.event.id);
    }
  }

  if (nodes.length === 0) return null;

  const activeTitle =
    activeNode &&
    (activeNode.event.note?.trim() ||
      taskTitleOf(activeNode.event.taskId) ||
      EVIDENCE_META[activeNode.event.kind].label);

  return (
    <div className="grid grid-cols-1 gap-4 md:grid-cols-[minmax(0,1.75fr)_minmax(0,1fr)]">
      <Card className="relative h-[250px] overflow-hidden p-0">
        <canvas
          ref={canvasRef}
          onClick={onCanvasClick}
          role="img"
          aria-label={`最近 7 天行动星图，共 ${nodes.length} 条真实证据`}
          className="h-full w-full cursor-pointer"
        />
        <div className="pointer-events-none absolute left-3.5 top-3 inline-flex items-center gap-2 rounded-pill border border-line bg-canvas/85 px-2.5 py-1 font-mono text-[11px] text-ink-2 backdrop-blur-sm">
          <span>7D CONSTELLATION</span>
          <span aria-hidden className="text-ink-3">·</span>
          <span className="num font-semibold text-action">
            {String(nodes.length).padStart(2, "0")} PROOFS
          </span>
        </div>
        <div className="pointer-events-none absolute bottom-3 right-3.5 flex items-center gap-3 font-mono text-[10px] text-ink-3">
          <span className="inline-flex items-center gap-1">
            <span className="h-2 w-2 rounded-full bg-action" />
            破壁
          </span>
          <span className="inline-flex items-center gap-1">
            <span className="h-2 w-2 rounded-full bg-ink" />
            推进
          </span>
          <span className="inline-flex items-center gap-1">
            <span className="h-2 w-2 rounded-full border border-ink" />
            停靠
          </span>
        </div>
      </Card>

      {activeNode ? (
        <Card className="flex flex-col justify-between gap-4 p-5">
          <div className="space-y-3">
            <div className="flex items-center justify-between gap-2 font-mono text-[11px]">
              <span
                className={
                  activeNode.event.kind === "session_completed"
                    ? "rounded-pill border border-action/45 bg-action-soft px-2.5 py-0.5 font-semibold text-action"
                    : "rounded-pill border border-line-strong bg-sunken px-2.5 py-0.5 text-ink"
                }
              >
                {symbolOf(activeNode.event.kind)} {EVIDENCE_META[activeNode.event.kind].label}
              </span>
              <span className="num text-ink-3">
                {activeNode.dayLabel} {formatTimeOfDay(activeNode.event.at)}
              </span>
            </div>

            <h2 className="t-h2 text-ink">{activeTitle}</h2>

            {activeNode.event.note ? (
              <p className="rounded-control border border-line bg-sunken/70 px-3 py-2 t-caption text-ink-2">
                「{activeNode.event.note}」
              </p>
            ) : null}
          </div>

          <div className="flex items-center justify-between border-t border-line pt-3 font-mono text-[11px] text-ink-3">
            <span className="num">
              {activeNode.event.minutes ? `${activeNode.event.minutes} MIN` : "FACT LOGGED"}
            </span>
            <span>VERIFIED PROOF</span>
          </div>
        </Card>
      ) : null}
    </div>
  );
}
