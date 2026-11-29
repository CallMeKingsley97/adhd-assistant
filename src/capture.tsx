import { createRoot } from "react-dom/client";

import { Providers } from "./app/providers";
import { CaptureBar } from "./features/capture/capture-bar";
import "./styles/index.css";

const root = document.getElementById("root");
if (!root) throw new Error("缺少 #root");

createRoot(root).render(
  <Providers windowKind="capture">
    <div className="w-full">
      <CaptureBar />
    </div>
  </Providers>,
);
