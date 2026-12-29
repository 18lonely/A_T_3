// Đo với kế hoạch lớn: 500 cue, 5000 lệnh có ảnh thu nhỏ, 200 input (NFR-04). Cần build trước.
import { writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { cpus } from "node:os";
import { join } from "node:path";
import { harness } from "./app.mjs";

const HTTP = 18288;
const THUMBS = 18298;
const PUSH = 18289;
const h = harness({ http: HTTP, cdp: 19533, push: PUSH });
writeFileSync(join(h.folder, "settings.toml"), `[thumbs]\nport = ${THUMBS}\n`);
await h.startSim("--push-port", PUSH, "--inputs", 200, "--thumb-port", THUMBS);
await h.startApp();
const { page } = h;
try {
  const key = (i) => `5e1f0000-0000-4000-8000-${i.toString(16).padStart(12, "0")}`;
  let yaml = "name: Kế hoạch lớn\ncues:\n";
  for (let c = 1; c <= 500; c++) {
    yaml += `  - id: c${c}\n    live_grafik: Cue số ${c}\n    laenge: "01:00"\n    notes: Ghi chú ${c}\n    vmix_commands:\n`;
    for (let i = 1; i <= 10; i++) {
      yaml += `      - { vmixCommand: Cut, inputKey: ${key(i)}, vmixInputData: { key: ${key(i)}, number: ${i}, title: "Nguồn ${i}" } }\n`;
    }
  }
  const path = join(h.folder, "lon.dplan");
  writeFileSync(path, yaml);
  await page.reload();
  await page.locator(".app").waitFor();
  const result = await page.evaluate(
    async ({ path, host }) => {
      const { invoke } = window.__TAURI_INTERNALS__;
      const frame = () => new Promise((ok) => requestAnimationFrame(ok));
      const until = async (test) => {
        while (!test()) await frame();
        await frame();
      };
      const timed = async (action, test) => {
        const start = performance.now();
        await action();
        await until(test);
        return Math.round(performance.now() - start);
      };
      await invoke("connect", { host, port: 8088 });
      await until(() => document.querySelectorAll(".inputs img.thumb").length > 190);
      const rows = () => document.querySelectorAll(".timeline li").length;
      const name = (i) => document.querySelectorAll(".cue-name")[i]?.textContent;
      const open = await timed(() => invoke("open_plan", { path }), () => rows() === 500);
      const id = document.querySelector("li .cue").dataset.cue;
      const move = await timed(
        () => invoke("edit_plan", { edit: { type: "moveCue", id, to: 1 } }),
        () => name(1) === "Cue số 1",
      );

      const box = document.querySelector(".timeline");
      const gaps = [];
      let last = await frame();
      for (let y = 0; y < box.scrollHeight; y += 160) {
        box.scrollTop = y;
        const now = await frame();
        gaps.push(now - last);
        last = now;
      }
      gaps.sort((a, b) => a - b);
      const at = (q) => Math.round(gaps[Math.floor(gaps.length * q)] * 10) / 10;
      const pictures = document.querySelectorAll(".timeline img.thumb").length;
      return { "ảnh trong timeline": pictures, "mở (ms)": open, "đổi chỗ một cue (ms)": move, "khung hình khi cuộn, giữa (ms)": at(0.5), "p95": at(0.95), "tệ nhất": at(0.999), "số khung": gaps.length };
    },
    { path, host: `127.0.0.1:${HTTP}` },
  );
  console.table(result);

  // Tally đổi: 1000 nút lệnh cùng đổi khung (FR-24). Tính từ lúc vMix nhận lệnh tới lúc vẽ xong.
  const times = [];
  for (let i = 0; i < 10; i++) {
    const frames = page.evaluate(async (wanted) => {
      const seen = () => document.querySelector(`.timeline .item-tally[data-tally="program"]`)?.parentElement.textContent.endsWith(wanted);
      for (let i = 0; i < 300 && !seen(); i++) await new Promise((ok) => requestAnimationFrame(ok));
      await new Promise((ok) => requestAnimationFrame(ok));
      return Date.now();
    }, `Nguồn ${(i % 2) + 1}`);
    const begin = Date.now();
    await h.call(`Function=CutDirect&Input=${(i % 2) + 1}`);
    times.push((await frames) - begin);
    await new Promise((ok) => setTimeout(ok, 200));
  }
  times.sort((a, b) => a - b);
  console.table({ "khung tally đổi, giữa (ms)": times[5], "tệ nhất": times[9] });

  // Đang phát: vMix giả lập nhận lệnh của 5000 nút, đồng hồ đếm và timeline bám theo (NFR-07).
  const cpu = async () => {
    const session = await h.browser.newBrowserCDPSession();
    const { processInfo } = await session.send("SystemInfo.getProcessInfo");
    const web = processInfo.reduce((sum, p) => sum + p.cpuTime, 0);
    const own = execFileSync("powershell", ["-NoProfile", "-Command", `(Get-Process -Id ${h.app.pid}).CPU.ToString([cultureinfo]::InvariantCulture)`]);
    return web + Number(own);
  };
  await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("play", { from: null }));
  await new Promise((ok) => setTimeout(ok, 2000));
  const [before, start] = [await cpu(), performance.now()];
  await new Promise((ok) => setTimeout(ok, 15000));
  const share = (await cpu() - before) / ((performance.now() - start) / 1000) / cpus().length;
  const jump = await page.evaluate(async () => {
    const { invoke } = window.__TAURI_INTERNALS__;
    const target = document.querySelectorAll("li .cue")[400];
    const begin = performance.now();
    await invoke("play", { from: target.dataset.cue });
    while (!target.dataset.running) await new Promise((ok) => requestAnimationFrame(ok));
    return Math.round(performance.now() - begin);
  });
  console.table({ "CPU khi phát (% cả máy)": Math.round(share * 1000) / 10, "nhảy tới cue 401 (ms)": jump });

  // Mở Mixer với 200 input: đồng hồ mức cập nhật mười lần mỗi giây trong lúc cuộn timeline.
  // Tìm theo vai trò trong cả trang mất hơn 7 giây vì có gần 68.000 phần tử, nên chỉ tìm trong cụm nút.
  await page.locator(".panel-toggles").getByRole("button", { name: "Mixer", exact: true }).click();
  await page.waitForFunction(() => document.querySelectorAll(".strip").length > 150);
  await new Promise((ok) => setTimeout(ok, 1500));
  const [mixerBefore, mixerStart] = [await cpu(), performance.now()];
  await new Promise((ok) => setTimeout(ok, 8000));
  const mixerShare = (await cpu() - mixerBefore) / ((performance.now() - mixerStart) / 1000) / cpus().length;
  const gaps = await page.evaluate(async () => {
    const frame = () => new Promise((ok) => requestAnimationFrame(ok));
    const box = document.querySelector(".timeline");
    const gaps = [];
    let last = await frame();
    for (let y = 0; y < 48000; y += 160) {
      box.scrollTop = y;
      const now = await frame();
      gaps.push(now - last);
      last = now;
    }
    return gaps.sort((a, b) => a - b);
  });
  console.table({
    "CPU khi mở Mixer (% cả máy)": Math.round(mixerShare * 1000) / 10,
    "cuộn khi mở Mixer, p95 (ms)": Math.round(gaps[Math.floor(gaps.length * 0.95)] * 10) / 10,
  });
} finally {
  await h.stopAll();
}
