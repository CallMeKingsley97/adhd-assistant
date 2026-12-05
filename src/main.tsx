import { createRoot } from "react-dom/client";

import { Providers } from "./app/providers";
import { MainShell } from "./features/main/main-shell";
import { isTauriRuntime } from "./lib/transport";
import "./styles/index.css";

// macOS 的 overlay 标题栏占据 WebView 顶部；浏览器和 Windows 保持原布局。
if (isTauriRuntime() && /Mac/i.test(navigator.platform)) {
  document.documentElement.dataset.windowChrome = "macos";
}

const root = document.getElementById("root");
if (!root) throw new Error("缺少 #root");

createRoot(root).render(
  <Providers windowKind="main">
    <div className="h-screen">
      <MainShell />
    </div>
  </Providers>,
);
