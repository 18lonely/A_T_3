import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  root: "ui",
  plugins: [react()],
  clearScreen: false,
  server: { host: "127.0.0.1", port: 1430, strictPort: true },
  build: {
    outDir: "../dist",
    emptyOutDir: true,
    // Trang máy tính bảng chạy trong Safari của iPad, từ bản 17 trở lên.
    target: ["chrome120", "safari17"],
    rolldownOptions: { input: { index: "ui/index.html", tablet: "ui/tablet.html", score: "ui/score.html", ticker: "ui/ticker.html" } },
  },
});
