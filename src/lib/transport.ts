/**
 * IPC 传输层适配器。
 *
 * 组件与 features 一律经 `lib/ipc` 调用，本文件是唯一接触
 * `@tauri-apps/api` 的位置。浏览器开发/静态走查时自动装载内存 mock。
 */
export interface UnlistenFn {
  (): void;
}

export interface Transport {
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
  listen<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn>;
}

type TauriWindow = Window & { __TAURI_INTERNALS__?: unknown };

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in (window as TauriWindow);
}

function createTauriTransport(): Transport {
  return {
    async invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
      const { invoke } = await import("@tauri-apps/api/core");
      return invoke<T>(command, args);
    },
    async listen<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> {
      const { listen } = await import("@tauri-apps/api/event");
      return listen<T>(event, (incoming) => handler(incoming.payload));
    },
  };
}

let current: Transport | null = null;

export function setTransport(transport: Transport): void {
  current = transport;
}

export function getTransport(): Transport {
  if (!current) {
    if (isTauriRuntime()) {
      current = createTauriTransport();
    } else {
      throw new Error("transport 尚未初始化：入口需先调用 ensureTransport()");
    }
  }
  return current;
}

/** 入口启动时调用一次：Tauri 用真实 invoke，浏览器用内存 mock。 */
export async function ensureTransport(): Promise<Transport> {
  if (current) return current;
  if (isTauriRuntime()) {
    current = createTauriTransport();
    return current;
  }
  const { createMockTransport } = await import("./mock-transport");
  current = createMockTransport();
  return current;
}
