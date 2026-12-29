import { createRoot } from "react-dom/client";
import "./overlay.css";
import "../shared/graphic.css";
import type { ScoreStyle } from "../shared/bindings/ScoreStyle";
import type { ScoreView } from "../shared/bindings/ScoreView";
import { ScoreGraphic, STYLES } from "../shared/ScoreGraphic";
import { usePolled } from "./poll";

/** `?style=minimal` cố định một kiểu, để mở nhiều kiểu cùng lúc trong nhiều input. */
const wanted = new URLSearchParams(location.search).get("style") as ScoreStyle | null;
const fixed = STYLES.find((style) => style === wanted);

function Overlay() {
  const view = usePolled<ScoreView>("/score/state");
  return view && <ScoreGraphic view={view} style={fixed ?? view.style} logo={(side, id) => `/score/logo/${side}.png?${id}`} />;
}

createRoot(document.getElementById("root")!).render(<Overlay />);
