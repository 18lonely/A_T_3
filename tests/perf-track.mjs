// CPU khi tự bám khuôn mặt: chưa bật, một camera, hai camera (NFR-07 và mục 15.6). Cần build trước.
import { execFileSync } from "node:child_process";
import { cpus } from "node:os";
import { harness } from "./app.mjs";

const HTTP = 20188;
const PUSH = 20189;
const SECONDS = 12;
const h = harness({ http: HTTP, cdp: 21433, push: PUSH });
await h.startDevices(20200);
await h.startSim("--push-port", PUSH);
await h.startApp();
try {
  const invoke = (command, args) => h.page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [command, args]);
  const camera = (name, wire) => ({
    id: name,
    name,
    link: { type: "visca", wire, host: "127.0.0.1", port: h.ports[wire], address: 1, firstPreset: 0 },
    speed: 100,
    presets: [],
    light: "off",
    tallyInput: null,
    green: false,
    track: { picture: `http://127.0.0.1:${h.ports.web}/_picture/${wire}.jpg`, onAir: "gentle", lost: "stay", lostPreset: 1 },
  });
  await invoke("connect", { host: `127.0.0.1:${HTTP}`, port: HTTP });
  await invoke("set_ptz_setup", { setup: { cameras: [camera("a", "tcp"), camera("b", "udp")] } });
  await h.setCamera("people=0&walk=12:10");
  const cpu = () =>
    Number(execFileSync("powershell", ["-NoProfile", "-Command", `(Get-Process -Id ${h.app.pid}).CPU.ToString([cultureinfo]::InvariantCulture)`]));
  const measure = async () => {
    await new Promise((ok) => setTimeout(ok, 2500));
    const [before, start] = [cpu(), performance.now()];
    await new Promise((ok) => setTimeout(ok, SECONDS * 1000));
    return ((cpu() - before) / ((performance.now() - start) / 1000)) * 100;
  };
  const rows = {};
  for (const [name, id] of [["chưa bật", null], ["một camera", "a"], ["hai camera", "b"]]) {
    if (id) await invoke("ptz_command", { camera: id, command: { cmd: "track", value: true } });
    const core = await measure();
    const states = (await invoke("ptz")).cameras.map((c) => c.track.state).join(", ");
    rows[name] = { "% một nhân": Math.round(core * 10) / 10, "% cả máy": Math.round((core / cpus().length) * 100) / 100, "trạng thái": states };
  }
  console.table(rows);
} finally {
  await h.stopAll();
}
