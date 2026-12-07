import { createRoot } from "react-dom/client";

import { Providers } from "./app/providers";
import { SettingsView } from "./features/settings/settings-view";
import "./styles/index.css";

const root = document.getElementById("root");
if (!root) throw new Error("缺少 #root");

createRoot(root).render(
  <Providers windowKind="settings">
    <div className="mono-canvas h-screen overflow-y-auto text-ink">
      <SettingsView />
    </div>
  </Providers>,
);
