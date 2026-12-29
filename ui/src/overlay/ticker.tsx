import { createRoot } from "react-dom/client";
import "./overlay.css";
import "../shared/graphic.css";
import { TickerGraphic, type TickerData } from "../shared/TickerGraphic";
import { usePolled } from "./poll";

function Overlay() {
  const data = usePolled<TickerData>("/ticker/state");
  return data && <TickerGraphic data={data} />;
}

createRoot(document.getElementById("root")!).render(<Overlay />);
