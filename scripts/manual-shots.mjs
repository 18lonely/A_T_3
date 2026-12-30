// Chụp lại ảnh cho tài liệu người dùng từ EXE thật với vMix và camera giả lập, vào docs/img.
// Cần build trước: npm run build:debug. Trong lúc chạy đừng dùng máy.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { harness } from "../tests/app.mjs";

const HTTP = 22088;
const PUSH = 22089;
// Cổng mặc định, để ảnh giống máy người dùng.
const WEB = 8570;
const PIN = "482913";
const out = join(import.meta.dirname, "../docs/img");
mkdirSync(out, { recursive: true });

const h = harness({ http: HTTP, cdp: 22133, push: PUSH });
writeFileSync(join(h.folder, "settings.toml"), "[thumbs]\nport = 22098\n");
const KEY = "5e1f0000-0000-4000-8000-0000000000";
let page;
const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
async function shot(name, target, options) {
  await page.mouse.move(2, 2);
  await wait(250);
  const path = join(out, `${name}.png`);
  await (target ?? page).screenshot({ path, animations: "disabled", ...options });
  console.log(name);
}
const size = async (width, height) => page.setViewportSize({ width, height });

const command = (name, number, title, holdMs = null, params = {}) => ({
  id: "", label: "", type: "vmix", function: name,
  input: { key: `${KEY}${number.toString(16).padStart(2, "0")}`, number, title, kind: "Capture" },
  params, holdMs, asText: false, noFade: false, noBus: false,
});
const cue = (name, length, after, items, color) => ({ id: "", name, length, after, items, color });

const browser = await chromium.launch({ channel: "msedge" });
try {
  await h.startDevices(22100);
  await h.startSim("--push-port", PUSH, "--version", "30.0.0.12", "--thumb-port", 22098);
  await h.startApp();
  page = h.page;
  await size(1280, 800);
  await shot("ket-noi");

  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
  await invoke("create_plan", { name: "Bản tin tối", date: "2026-12-28" });
  const cues = [
    cue("Hình hiệu", 20, "continue", [command("Cut", 6, "Hình hiệu mở đầu.mp4"), command("PreviewInput", 2, "Cam 2 · Dẫn chương trình")], "blue"),
    cue("Chào khán giả", 45, "waitGo", [command("Fade", 2, "Cam 2 · Dẫn chương trình", null, { Duration: "500" }), command("Cut", 1, "Cam 1 · Toàn cảnh")], "cyan"),
    cue("Phóng sự", 150, "continue", [command("Cut", 7, "Phóng sự"), command("PreviewInput", 3, "Cam 3 · Khách mời")], "amber"),
    cue("Phỏng vấn khách mời", 300, "waitGo", [command("Cut", 3, "Cam 3 · Khách mời"), command("Cut", 2, "Cam 2 · Dẫn chương trình"), command("Cut", 1, "Cam 1 · Toàn cảnh")], "green"),
    cue("Kết", 30, "loopUntilGo", [command("Cut", 1, "Cam 1 · Toàn cảnh")], "violet"),
  ];
  for (const [at, cue] of cues.entries()) await invoke("edit_plan", { edit: { type: "insertCue", at, cue } });
  await page.locator(".timeline li").nth(4).waitFor();
  await wait(2500);
  await shot("man-chinh");

  await page.getByRole("button", { name: "Kế hoạch" }).first().click();
  await shot("menu", page, { clip: { x: 0, y: 0, width: 460, height: 300 } });
  await page.keyboard.press("Escape");

  await page.locator("li .cue").nth(1).locator(".cue-time").dblclick();
  await dialog().waitFor();
  await shot("sua-cue", dialog());
  await dialog().getByRole("tab", { name: /^Lệnh/ }).click();
  await shot("tao-lenh", dialog());
  await page.keyboard.press("Escape");
  await dialog().waitFor({ state: "detached" }).catch(() => {});

  // Cue ngắn để tới lúc Chờ GO nhanh.
  await invoke("edit_plan", { edit: { type: "insertCue", at: 0, cue: cue("Đếm ngược", 1, "waitGo", [command("Cut", 1, "Cam 1 · Toàn cảnh")], "red") } });
  await page.locator(".timeline li").nth(5).waitFor();
  await page.locator("li .cue-name").first().click();
  await page.locator(".playback").getByRole("button", { name: /^Phát/ }).click();
  await page.locator('.playback[data-state="holding"]').waitFor();
  await shot("cho-go");
  await page.locator(".vmix-tools > button").nth(1).click();
  await page.locator(".overlay-panel:popover-open").waitFor();
  const choose = async (name, number) => {
    await button(name, page.locator(".overlay-panel")).focus();
    await page.keyboard.type(String(number));
    await page.locator(".input-combo-list:popover-open [aria-selected=true]").waitFor();
    await page.keyboard.press("Enter");
    await wait(150);
  };
  await choose("Input của kênh 1", 11);
  await choose("Input của kênh 2", 15);
  for (const number of [14, 3, 16]) await choose("Thêm overlay", number);
  // Ô chọn chờ lõi trả lời mới đổi, nên không dùng `check` được.
  await page.getByLabel("Bật kênh 1 khi phát").click();
  await page.getByLabel("Bật kênh 2 khi phát").click();
  await wait(300);
  await page.getByLabel("Chế độ của kênh 2").selectOption({ label: "Nhường cue" });
  await shot("overlay", page.locator(".overlay-panel:popover-open"));
  await page.keyboard.press("Escape");
  await button("Dừng", page.locator(".playback")).click();
  await page.locator('.playback[data-state="idle"]').waitFor();
  await invoke("undo");
  while (await page.locator(".timeline li").count() > 5) await invoke("undo");

  await size(1280, 900);
  await button("vMix").click();
  await button("Mixer").click();
  const side = (name) => page.getByRole("complementary", { name });
  await wait(600);
  await shot("mixer", side("Mixer"));
  await button("Mixer").click();
  await button("Replay").click();
  await wait(400);
  await shot("replay", side("Replay"));
  await button("Replay").click();

  const track = (picture) => ({ picture, onAir: "gentle", lost: "home", lostPreset: 1 });
  const setup = await invoke("ptz_setup");
  await invoke("set_ptz_setup", {
    setup: {
      ...setup,
      cameras: [
        {
          id: "bục", name: "Cam bục", link: { type: "visca", wire: "tcp", host: "127.0.0.1", port: h.ports.tcp, address: 1, firstPreset: 0 },
          speed: 60, presets: [{ number: 1, name: "Bục", input: null }, { number: 2, name: "Toàn", input: null }], light: "follow",
          tallyInput: { key: `${KEY}05`, number: 5, title: "Phóng viên tại Đà Nẵng", kind: "Capture" }, green: false,
          track: track(`http://127.0.0.1:${h.ports.web}/_picture/tcp.jpg`),
        },
      ],
    },
  }).catch((error) => console.log("khai báo camera:", error.message));
  await button("PTZ").click();
  await h.setCamera("people=6");
  await page.getByRole("button", { name: "Bật", exact: true }).first().click();
  await page.getByText("Đang bám.").waitFor({ timeout: 12000 });
  await page.getByText("Tự động bám khuôn mặt").first().click();
  await wait(400);
  await shot("ptz", side("PTZ").or(side("Camera PTZ")).first());
  await button("PTZ").click();
  await button("vMix").click();

  const order = (order) => invoke("score_order", { order });
  await invoke("score_edit", { edit: { type: "sport", sport: "volleyball" } });
  const team = (side, name, code) => invoke("score_edit", { edit: { type: "team", side, name, code, color: null } });
  await team("home", "Sông Lam", "SLA");
  await team("away", "Biển Đông", "BDG");
  for (const side of ["home", "home", "away", "home", "away", "home", "home"]) await order({ cmd: "add", side, value: 1 });
  await button("Bảng tỷ số và ticker").click();
  await dialog().waitFor();
  await shot("ty-so", dialog());
  await page.keyboard.press("Escape");

  await invoke("set_web_pin", { pin: PIN });
  await invoke("set_web", { settings: { enabled: true, lan: false, port: WEB } });
  await button("Cài đặt").click();
  await dialog().getByRole("tab", { name: "Web Controller" }).click();
  await wait(400);
  await shot("web-controller", dialog());
  await page.keyboard.press("Escape");
  await button("Nhật ký").click();
  await wait(500);
  // Đường dẫn thật có tên người dùng của máy chụp.
  await dialog().evaluate((box) => {
    const walk = document.createTreeWalker(box, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) if (/AppData/.test(walk.currentNode.data)) walk.currentNode.data = "C:\\Users\\…\\AppData\\Local\\RecMedia Director\\logs";
  });
  await shot("nhat-ky", dialog());
  await page.keyboard.press("Escape");
  await button("Xuất").click();
  await dialog().getByRole("tab", { name: "Companion" }).click().catch(() => {});
  await wait(500);
  await shot("companion", dialog());
  await page.keyboard.press("Escape");

  const context = await browser.newContext({ viewport: { width: 1180, height: 820 }, hasTouch: true, isMobile: true });
  const tablet = await context.newPage();
  await tablet.goto(`http://127.0.0.1:${WEB}/`);
  for (const digit of PIN) await button(digit, tablet).tap();
  await button("Vào", tablet).tap();
  await tablet.locator('.tablet[data-link="live"]').waitFor();
  await wait(1200);
  await tablet.screenshot({ path: join(out, "may-tinh-bang.png") });
  console.log("may-tinh-bang");
} finally {
  await browser.close();
  await h.stopAll();
}
