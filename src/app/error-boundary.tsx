import { Component, type ErrorInfo, type ReactNode } from "react";

interface Props {
  children: ReactNode;
}

interface State {
  hasError: boolean;
  message: string;
}

/** 错误边界：只展示可恢复入口，不暴露堆栈给用户。 */
export class ErrorBoundary extends Component<Props, State> {
  override state: State = { hasError: false, message: "" };

  static getDerivedStateFromError(error: unknown): State {
    return {
      hasError: true,
      message: error instanceof Error ? error.message : "未知错误",
    };
  }

  override componentDidCatch(error: Error, info: ErrorInfo): void {
    if (typeof console !== "undefined") {
      console.error("[ui] 渲染失败", error, info.componentStack);
    }
  }

  override render(): ReactNode {
    if (!this.state.hasError) return this.props.children;
    return (
      <div className="flex min-h-[12rem] flex-col items-center justify-center gap-3 p-6 text-center">
        <p className="t-body text-ink">这个界面暂时没能显示出来。</p>
        <p className="t-caption text-ink-2">你的记录还在本机，可以重新加载再试。</p>
        <button
          type="button"
          onClick={() => window.location.reload()}
          className="h-12 rounded-control border border-line-strong bg-surface px-5 t-body-strong text-ink hover:bg-sunken"
        >
          重新加载
        </button>
      </div>
    );
  }
}
