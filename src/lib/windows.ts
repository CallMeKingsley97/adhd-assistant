/** 窗口打开/交接辅助：Tauri 走命令，浏览器走页面路由。 */
import { ipc, type WindowLabel } from "./ipc";
import { isTauriRuntime } from "./transport";

interface WindowSpec {
  path: string;
  width: number;
  height: number;
}

const SPECS: Record<WindowLabel, WindowSpec> = {
  main: { path: "/index.html", width: 900, height: 700 },
  capture: { path: "/capture.html", width: 560, height: 64 },
  bar: { path: "/bar.html", width: 320, height: 44 },
  settings: { path: "/settings.html", width: 720, height: 640 },
};

export async function openWindow(label: WindowLabel): Promise<void> {
  if (isTauriRuntime()) {
    await ipc.windowShow(label);
    return;
  }
  const spec = SPECS[label];
  const features = `popup=yes,width=${spec.width},height=${spec.height}`;
  window.open(spec.path, `adhd-${label}`, features);
}

/** 浏览器演示：捕获窗提交后无法与主窗口共享内存后端，用查询参数交接。 */
export function browserHandoff(query: Record<string, string>): void {
  const params = new URLSearchParams(query);
  window.location.assign(`${SPECS.main.path}?${params.toString()}`);
}

export function isBrowserDemo(): boolean {
  return !isTauriRuntime();
}

/** 捕获窗三态高度（逻辑像素，与后端 `routes::capture::height` 保持一致）。 */
export const CAPTURE_HEIGHT = {
  input: 64,
  result: 176,
  crisis: 340,
} as const;

/**
 * 把捕获窗调整到指定高度。
 *
 * 后端在 `capture_submit` 时会把窗口加高，但**不会**在用户关掉危机卡时缩回；
 * 前端回到输入态时自己收一下，否则会留下一大片空白窗口。
 * 浏览器演示下什么都不做。
 */
export async function setCaptureHeight(height: number): Promise<void> {
  if (!isTauriRuntime()) return;
  try {
    const { getCurrentWindow, LogicalSize } = await import("@tauri-apps/api/window");
    const win = getCurrentWindow();
    const scale = await win.scaleFactor();
    const size = await win.outerSize();
    await win.setSize(new LogicalSize(size.width / scale, height));
  } catch {
    // 调整失败不影响功能：下一次唤出时后端会复位。
  }
}

export function closeCurrentWindow(): void {
  window.close();
}

/** 从捕获窗进入主窗：Tauri 直接展示，浏览器带上演示参数。 */
export async function moveToMain(demo: Record<string, string> = {}): Promise<void> {
  const handoff = demo.taskId ? ({ kind: "breakdown", taskId: demo.taskId } as const) : null;
  if (isTauriRuntime()) {
    await ipc.windowShow("main", handoff);
    closeCurrentWindow();
    return;
  }
  browserHandoff(demo);
}
