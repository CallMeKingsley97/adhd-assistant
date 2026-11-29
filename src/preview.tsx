import { createRoot } from "react-dom/client";

import { PreviewPage } from "./dev/preview-page";
import { createMockTransport } from "./lib/mock-transport";
import { setTransport } from "./lib/transport";
import "./styles/index.css";

const root = document.getElementById("root");
if (!root) throw new Error("缺少 #root");

// 预览页不依赖后端：先装内存 mock，再挂载真实组件。
setTransport(createMockTransport());

createRoot(root).render(<PreviewPage />);
