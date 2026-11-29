import { createRoot } from "react-dom/client";

import { Providers } from "./app/providers";
import { MainShell } from "./features/main/main-shell";
import "./styles/index.css";

const root = document.getElementById("root");
if (!root) throw new Error("缺少 #root");

createRoot(root).render(
  <Providers windowKind="main">
    <div className="h-screen">
      <MainShell />
    </div>
  </Providers>,
);
