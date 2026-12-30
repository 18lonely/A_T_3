import { createRoot } from "react-dom/client";
import "../shared/tokens.css";
import "../shared/base.css";
import "../shared/console.css";
import "../shared/graphic.css";
import "../shared/score.css";
import "./tablet.css";
import "../shared/motion.css";
import { ThumbProvider } from "../shared/thumbs";
import { App } from "./App";
import { httpBackend } from "./backend";

document.documentElement.dataset.theme = localStorage.getItem("theme") ?? "dark";
createRoot(document.getElementById("root")!).render(
  <ThumbProvider backend={httpBackend}>
    <App backend={httpBackend} />
  </ThumbProvider>,
);
