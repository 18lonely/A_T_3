import { getCurrentWindow } from "@tauri-apps/api/window";
import type { ReactNode } from "react";
import { createRoot } from "react-dom/client";
import "../shared/tokens.css";
import "../shared/base.css";
import "../shared/console.css";
import "../shared/graphic.css";
import "../shared/score.css";
import "./styles.css";
import "./plan.css";
import "./dialogs.css";
import "./sides.css";
import "../shared/motion.css";
import { setCatalog } from "../shared/commands";
import { App } from "./App";
import { tauriBackend } from "./backend";
import { Mini } from "./Mini";
import { ThumbProvider } from "../shared/thumbs";

const settings = await tauriBackend.settings();
document.documentElement.dataset.theme = settings.theme;
const render = (content: ReactNode) => createRoot(document.getElementById("root")!).render(content);

if (getCurrentWindow().label === "mini") {
  render(<Mini backend={tauriBackend} />);
} else {
  setCatalog(await tauriBackend.catalog());
  render(
    <ThumbProvider backend={tauriBackend}>
      <App backend={tauriBackend} initial={settings} />
    </ThumbProvider>,
  );
}
