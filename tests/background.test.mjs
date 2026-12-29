// Show chạy tiếp khi đóng cửa sổ, khay hệ thống và chỉ mở một bản, trên EXE thật với vMix giả lập.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";
import { clickTray, closeMini, closeWindow, openFromTray, quitFromTray, shown, windows } from "./win.mjs";

const HTTP = 19088;
const PUSH = 19089;
const h = harness({ http: HTTP, cdp: 20333, push: PUSH });
const { see, shot } = h;
const KEY = "5e1f0000-0000-4000-8000-00000000000";
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const playback = () => invoke("playback");
const state = async () => (await playback()).state;
const visible = () => shown(h.app.pid);
const onlyMain = { main: true, mini: null };
const commands = async () => {
  const text = await (await fetch(`http://127.0.0.1:${HTTP}/_commands`)).text();
  const lines = text.split("\n").filter((line) => line && !line.includes("SnapshotInput"));
  return lines.map((line) => line.replace(/^\d+ Function=/, "").replaceAll(KEY, "#"));
};
/** Trang của ô trạng thái. */
async function mini() {
  for (let i = 0; i < 60; i++) {
    for (const other of h.browser.contexts()[0].pages()) {
      if (other !== page && !other.isClosed() && (await other.locator(".mini").count().catch(() => 0))) return other;
    }
    await new Promise((ok) => setTimeout(ok, 100));
  }
  throw new Error("không thấy ô trạng thái");
}
const command = (name, number) => ({
  id: "",
  label: "",
  type: "vmix",
  function: name,
  input: { key: `${KEY}${number}`, number, title: `Cam ${number}`, kind: "Capture" },
  params: {},
  holdMs: null,
  asText: false,
});
const cue = (name, length, after, items) => ({ id: "", name, length, after, items });
async function open(cues) {
  await invoke("create_plan", { name: "Đêm nhạc", date: "2026-12-28" });
  for (const [at, cue] of cues.entries()) await invoke("edit_plan", { edit: { type: "insertCue", at, cue } });
}

before(async () => {
  await h.startSim("--push-port", PUSH);
  await h.startApp();
  page = h.page;
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
});
after(h.stopAll);

test("đóng cửa sổ khi đang phát: show chạy tiếp, ô trạng thái luôn hiện", async () => {
  await open([
    cue("Mở màn", 59, "continue", [command("Cut", 2)]),
    cue("Phỏng vấn khách mời trong trường quay", 2, "waitGo", [command("Cut", 3)]),
    cue("Kết", 2, "continue", [command("Cut", 1)]),
  ]);
  assert.deepEqual(await visible(), onlyMain);
  await invoke("play", { from: null });
  await until(async () => (await commands()).at(-1), "Cut&Input=#2");
  await closeWindow(h.app.pid);
  await until(visible, { main: false, mini: "Đang phát" });
  const small = (await windows(h.app.pid)).find((w) => w.visible && w.title.startsWith("Đang phát"));
  assert.equal(small.topmost, true, "ô trạng thái phải nằm trên cùng");
  const status = await mini();
  await status.getByText("1/3 · Mở màn").waitFor();
  assert.match(await status.locator(".mini-time").innerText(), /^00:[345]\d$/);
  if (process.env.SHOTS) await status.screenshot({ path: join(process.env.SHOTS, "b1-dang-phat.png") });

  // Hết giờ thì cue kế tự chạy, vMix nhận đúng lệnh dù không còn cửa sổ nào của kế hoạch.
  // Rút ngắn cue ở đây chứ không đặt ngắn từ đầu, để máy bận cũng kịp thấy cue 1.
  const [first] = (await invoke("plan")).plan.cues;
  await invoke("edit_plan", { edit: { type: "updateCue", cue: { ...first, length: 1 } } });
  await until(async () => (await commands()).at(-1), "Cut&Input=#3");
  await status.getByText("2/3 · Phỏng vấn khách mời trong trường quay").waitFor();
  await until(visible, { main: false, mini: "CHỜ GO" });
  await status.locator('.mini[data-state="holding"]').waitFor();
  if (process.env.SHOTS) await status.screenshot({ path: join(process.env.SHOTS, "b2-cho-go.png") });
  await status.getByRole("button", { name: "Mở cửa sổ" }).click();
  await until(visible, onlyMain);
  assert.equal(await state(), "holding");
  await page.locator('li .cue[data-running="holding"]', { hasText: "Phỏng vấn" }).waitFor();
  await shot("b3-mo-lai");
});

test("mở app lần thứ hai thì hiện lại cửa sổ đang chạy, không tạo bản thứ hai", async () => {
  await closeWindow(h.app.pid);
  await until(visible, { main: false, mini: "CHỜ GO" });
  const before = await commands();
  const requests = async () => /(\d+) TCP SUBSCRIBE TALLY/.exec(await h.requests())[1];
  const links = await requests();
  assert.equal(await h.launchAgain(), 0);
  await until(visible, onlyMain);
  assert.equal(await state(), "holding");
  assert.deepEqual(await commands(), before);
  assert.equal(await requests(), links, "bản thứ hai không được nối vMix");
  const [file] = readdirSync(join(h.folder, "logs"));
  const log = readFileSync(join(h.folder, "logs", file), "utf8");
  assert.equal(log.match(/"event":"opened"/g).length, 1);
});

test("khay hệ thống: bấm để mở lại, Thoát app thì vẫn hỏi", async () => {
  await closeWindow(h.app.pid);
  await until(visible, { main: false, mini: "CHỜ GO" });
  await clickTray(h.app.pid);
  await until(visible, onlyMain);

  await closeWindow(h.app.pid);
  await until(visible, { main: false, mini: "CHỜ GO" });
  await openFromTray(h.app.pid);
  await until(visible, onlyMain);
  assert.equal(await page.locator("dialog[open]").count(), 0);

  await closeWindow(h.app.pid);
  await until(visible, { main: false, mini: "CHỜ GO" });
  await quitFromTray(h.app.pid);
  await until(visible, onlyMain);
  await see("Thoát lúc này thì các cue sau không chạy nữa");
  await shot("b4-hoi-khi-thoat");
  await button("Ở lại", dialog()).click();
  assert.equal(await state(), "holding");

  // Không đóng riêng được ô trạng thái, vì như vậy show chạy mà không ai thấy.
  await closeWindow(h.app.pid);
  await until(visible, { main: false, mini: "CHỜ GO" });
  await closeMini(h.app.pid);
  await until(visible, onlyMain);
});

test("hết chương trình khi đang ẩn thì vẫn báo, không tự biến mất", async () => {
  await closeWindow(h.app.pid);
  await until(visible, { main: false, mini: "CHỜ GO" });
  await invoke("go", { held: (await playback()).cue, from: null });
  await until(visible, { main: false, mini: "Đang phát" });
  await until(visible, { main: false, mini: "Không phát" });
  const status = await mini();
  await status.getByText("Đã hết chương trình").waitFor();
  await status.getByText("App vẫn đang chạy ngầm").waitFor();
  if (process.env.SHOTS) await status.screenshot({ path: join(process.env.SHOTS, "b5-da-het.png") });
  assert.equal(h.app.exitCode, null);
  await invoke("open_main");
  await until(visible, onlyMain);
});

test("đang chờ hẹn giờ thì đóng cửa sổ không làm mất hẹn giờ", async () => {
  await button("Chuyển sang giao diện sáng").click();
  const at = new Date(Date.now() + 6000);
  const seconds = at.getHours() * 3600 + at.getMinutes() * 60 + at.getSeconds();
  await invoke("set_schedule", { schedule: { repeat: "once", at: seconds } });
  await closeWindow(h.app.pid);
  await until(visible, { main: false, mini: "Đang chờ hẹn giờ" });
  const status = await mini();
  await status.getByText(`Phát lúc ${at.toTimeString().slice(0, 8)}`).waitFor();
  if (process.env.SHOTS) await status.screenshot({ path: join(process.env.SHOTS, "b6-hen-gio-sang.png") });
  await status.getByText("1/3 · Mở màn").waitFor({ timeout: 8000 });
  if (process.env.SHOTS) await status.screenshot({ path: join(process.env.SHOTS, "b7-dang-phat-sang.png") });
  assert.equal((await visible()).main, false);
});

test("Dừng và thoát từ khay: hỏi tiếp phần chưa lưu, rồi thoát hẳn và khép nhật ký", async () => {
  await quitFromTray(h.app.pid);
  await until(visible, onlyMain);
  await button("Dừng và thoát", dialog()).click();
  await see("trước khi đóng?");
  assert.equal(await state(), "idle");
  const exited = new Promise((ok) => h.app.once("exit", ok));
  await button("Không lưu", dialog()).click().catch((error) => assert.match(String(error), /has been closed/));
  assert.equal(await exited, 0);
  assert.deepEqual(await windows(h.app.pid), []);
  const [file] = readdirSync(join(h.folder, "logs"));
  const lines = readFileSync(join(h.folder, "logs", file), "utf8").trim().split("\n").map((line) => JSON.parse(line));
  assert.deepEqual(lines.filter((line) => line.event === "air").slice(-1).map(({ input, lost }) => [input, lost]), [[null, true]]);
});

test("không còn gì đang chạy thì đóng cửa sổ là thoát app", async () => {
  await h.browser.close();
  await h.startApp();
  page = h.page;
  const exited = new Promise((ok) => h.app.once("exit", ok));
  await closeWindow(h.app.pid);
  assert.equal(await exited, 0);
});
