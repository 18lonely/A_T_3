// Màn hình nhật ký và Cài đặt trên EXE thật, chỉ với vMix giả lập.
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";

const HTTP = 18988;
const PUSH = 18989;
const h = harness({ http: HTTP, cdp: 20233, push: PUSH });
const { see, shot, pick } = h;
const KEY = "5e1f0000-0000-4000-8000-00000000000";
const file = (name) => join(h.folder, name);
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const cells = (index) => dialog().locator(`tbody tr td:nth-child(${index})`).allInnerTexts();
const settings = () => readFileSync(file("settings.toml"), "utf8");
const tab = (name) => dialog().getByRole("tab", { name, exact: true }).click();

const command = (name, number, title) => ({
  id: "",
  label: "",
  type: "vmix",
  function: name,
  input: { key: `${KEY}${number}`, number, title, kind: "Capture" },
  params: {},
  holdMs: 0,
  asText: false,
});

before(async () => {
  // Nhật ký của một ngày trước, có dòng do bản cũ ghi và dòng lạ.
  mkdirSync(file("logs"));
  const old = [
    { at: "2026-12-27 21:00:00.000", event: "command", item: "Cam 9", request: "Function=Cut", outcome: "unknown", took_ms: 600 },
    { at: "2026-12-27 21:00:01.000", event: "sauNay" },
    { at: "2026-12-27 21:00:02.000", event: "air", slot: 0, input: { key: "a", number: 9, title: "Cam 9" } },
  ];
  writeFileSync(file("logs/phat-2026-12-27.jsonl"), old.map((line) => `${JSON.stringify(line)}\n`).join(""));
  await h.startSim("--push-port", PUSH);
  await h.startApp();
  page = h.page;
  // Không mở Explorer thật khi thử.
  await page.evaluate(() => {
    const real = window.fetch;
    window.opened = 0;
    window.fetch = (url, init) =>
      /ipc\.localhost\/open_log_folder/.test(String(url))
        ? ((window.opened += 1), Promise.resolve(new Response("null", { headers: { "Content-Type": "application/json", "Tauri-Response": "ok" } })))
        : real(url, init);
  });
});
after(h.stopAll);

test("Cài đặt vMix: kiểm tra địa chỉ rồi kết nối", async () => {
  await button("Cài đặt").click();
  await tab("vMix");
  await dialog().getByLabel("Địa chỉ máy vMix").fill("127.0.0.1");
  await dialog().getByLabel("Cổng", { exact: true }).fill("1");
  await button("Kiểm tra", dialog()).click();
  await dialog().getByText("Không kết nối được vMix ở 127.0.0.1:1").waitFor();
  await dialog().getByLabel("Cổng", { exact: true }).fill(String(HTTP));
  await button("Kiểm tra", dialog()).click();
  await see("Có vMix giả lập, 22 input.");
  assert.equal((await invoke("connection")).phase, "idle", "kiểm tra không được đổi máy đang nối");
  await button("Kết nối", dialog()).click();
  await see("Nhận tally tức thời qua cổng TCP 8099.");
  await see("Đang nối vMix giả lập, app gửi được lệnh.");
  await shot("s1-cai-dat-vmix");
});

test("Cài đặt phát ghi sẵn vào kế hoạch mới", async () => {
  await tab("Phát");
  await dialog().getByLabel("Khi kéo input vào cue").selectOption("Fade");
  await dialog().getByLabel("Fade âm lượng khi input lên Program").click();
  await dialog().getByRole("group", { name: "Bật thêm bus khi input lên Program" }).getByLabel("B", { exact: true }).click();
  await shot("s2-cai-dat-phat");
  await until(() => /\[newPlan\]/.test(settings()), true);
  await button("Đóng", dialog().locator("> footer")).click();
  await invoke("create_plan", { name: "Bản tin", date: "2026-12-28" });
  const { info } = (await invoke("plan")).plan;
  assert.deepEqual([info.dragEffect, info.fade.on, info.buses, info.date], ["Fade", true, ["B"], "2026-12-28"]);
  // Kế hoạch đang mở không đổi theo Cài đặt, và mở được Thông tin từ đây.
  await button("Cài đặt").click();
  await dialog().getByLabel("Khi kéo input vào cue").selectOption("Cut");
  await dialog().getByLabel("Fade âm lượng khi input lên Program").click();
  await dialog().getByLabel("B", { exact: true }).click();
  assert.equal((await invoke("plan")).plan.info.dragEffect, "Fade");
  await button("Mở Thông tin", dialog()).click();
  await dialog().getByText("Lịch trình").waitFor();
  await page.keyboard.press("Escape");
});

test("Cài đặt ảnh, phím tắt, giao diện có hiệu lực ngay và được nhớ", async () => {
  await button("Cài đặt").click();
  await tab("Ảnh thu nhỏ");
  await see("app tự chụp qua vMix trên máy này");
  const port = dialog().getByLabel("Cổng của máy chủ ảnh trên máy vMix");
  await port.fill("99999");
  await see("Nhập một số từ 1 đến 65535.");
  assert.equal(await button("Áp dụng", dialog()).isDisabled(), true);
  await port.fill("18997");
  await button("Áp dụng", dialog()).click();
  await dialog().getByLabel("Làm mới toàn bộ ảnh").selectOption({ label: "Mỗi 5 phút" });
  await until(() => /port = 18997\s+refreshSeconds = 300/.test(settings()), true);
  await dialog().getByLabel("Nhắc khi không lấy được ảnh").click();
  assert.equal(await page.evaluate(() => localStorage.getItem("thumb-hint")), "hide");
  await shot("s3-cai-dat-anh");

  await tab("Phím tắt");
  await dialog().getByLabel("Bật phím tắt vMix").click();
  await until(() => /vmixKeys = false/.test(settings()), true);
  await shot("s4-cai-dat-phim");
  await dialog().getByLabel("Bật phím tắt vMix").click();

  await tab("Chung");
  await button("Sáng", dialog()).click();
  await until(() => page.evaluate(() => document.documentElement.dataset.theme), "light");
  await see(`Phiên bản ${JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")).version}`);
  await shot("s5-cai-dat-chung-sang");
  await button("Tối", dialog()).click();
  assert.match(settings(), /theme = "dark"/);

  await tab("Nhật ký");
  await until(() => dialog().locator(".log-folder").innerText(), file("logs"));
  await button("Mở thư mục", dialog()).click();
  await until(() => page.evaluate(() => window.opened), 1);
  await button("Xem nhật ký", dialog()).click();
  await dialog().getByRole("tab", { name: "Nhật ký lệnh" }).waitFor();
  await page.keyboard.press("Escape");
});

test("nhật ký lệnh: nguồn, kết quả, tự làm mới, lọc", async () => {
  // Bỏ fade và bus của ca trước, để mỗi lệnh là một dòng đơn giản.
  await invoke("create_plan", { name: "Bản tin", date: "2026-12-28" });
  const cues = [
    { id: "", name: "Mở màn", length: 1, after: "waitGo", items: [command("Cut", 2, "Cam 2"), command("HamLa", 3, "Cam 3")] },
    { id: "", name: "Quảng cáo", length: 60, after: "continue", items: [] },
  ];
  for (const [at, cue] of cues.entries()) await invoke("edit_plan", { edit: { type: "insertCue", at, cue } });
  await invoke("play", { from: null });
  await until(async () => (await invoke("playback")).state, "holding");
  await page.locator("li .cue [data-item]").first().click();
  await button("Nhật ký").click();
  await until(() => cells(3), [
    "Cut: Cam 2",
    "HamLa: Cam 3",
    "Cut: Cam 2",
    "Vào cue 1: Mở màn",
    "Mở app",
  ]);
  assert.deepEqual(await cells(2), ["Bấm trong app", "Tự chạy", "Tự chạy", "", ""]);
  assert.deepEqual((await cells(4)).slice(0, 3), ["Xong", "vMix báo lỗi", "Xong"]);
  assert.match((await cells(1))[0], /^\d\d:\d\d:\d\d\.\d{3}$/);
  await shot("s6-nhat-ky-lenh-toi");

  // Đang mở mà có lệnh mới thì tự hiện, không cần bấm gì.
  await page.keyboard.press("g");
  await until(async () => (await cells(3)).slice(0, 2), ["Vào cue 2: Quảng cáo", "GO"]);
  await dialog().getByLabel("Chỉ hiện lỗi").click();
  await until(() => cells(3), ["HamLa: Cam 3"]);
  await dialog().getByLabel("Chỉ hiện lỗi").click();
  await dialog().getByLabel("Lọc theo tên, lệnh, kết quả").fill("quang cao");
  await until(() => cells(3), ["Vào cue 2: Quảng cáo"]);
  await see("Hiện 1 trên 7 dòng");
  await page.keyboard.press("Escape");
  assert.equal(await page.locator("dialog[open]").count(), 1, "Esc lần đầu chỉ xóa bộ lọc");
});

test("nhật ký phát: ai lên sóng từ lúc nào đến lúc nào", async () => {
  await dialog().getByRole("tab", { name: "Nhật ký phát" }).click();
  await until(async () => (await cells(5)).sort(), ["1. Cam 1 · Toàn cảnh", "11. Logo chương trình.png", "2. Cam 2 · Dẫn chương trình"].sort());
  await h.call("Function=CutDirect&Input=7");
  await until(async () => (await cells(5))[0], "7. Phóng sự · Bóng đá trẻ.mp4");
  assert.equal((await cells(2))[0], "Đang lên sóng");
  const rows = await dialog().locator("tbody tr").allInnerTexts();
  const ended = rows.find((row) => row.includes("Cam 2"));
  assert.match(ended, /\d\d:\d\d:\d\d\s+\d\d:\d\d:\d\d\s+00:\d\d\s+Program/);
  await shot("s7-nhat-ky-phat-toi");
});

test("xuất CSV mở được bằng Excel", async () => {
  await pick(file("phat.csv"));
  await button("Xuất CSV", dialog()).click();
  await see("Đã xuất phat.csv");
  const air = readFileSync(file("phat.csv"), "utf8");
  assert.ok(air.startsWith("\ufeffNgày;Lên sóng;Kết thúc;Thời lượng;Vị trí;Số;Input;Mục;Ghi chú\r\n"));
  assert.match(air, /;Program;2;Cam 2 · Dẫn chương trình;;\r\n/);
  assert.match(air, /;Program;7;Phóng sự · Bóng đá trẻ.mp4;;Đang lên sóng\r\n/);
  await dialog().getByRole("tab", { name: "Nhật ký lệnh" }).click();
  await pick(file("lenh.csv"));
  await button("Xuất CSV", dialog()).click();
  await see("Đã xuất lenh.csv");
  assert.match(readFileSync(file("lenh.csv"), "utf8"), /;Tự chạy;Cut: Cam 2;Xong;;Function=Cut&Input=\S+;\d+\r\n/);
});

test("xem ngày cũ, dòng của bản trước và lần app bị tắt ngang", async () => {
  await dialog().getByLabel("Ngày").selectOption({ label: "27/12/2026" });
  await until(() => cells(3), ["Cam 9"]);
  assert.deepEqual([await cells(2), await cells(4)], [[""], ["Chưa rõ kết quả"]]);
  await dialog().getByRole("tab", { name: "Nhật ký phát" }).click();
  await until(() => cells(5), ["9. Cam 9"]);
  await dialog().getByRole("img", { name: /Không rõ lúc kết thúc/ }).waitFor();
  await page.keyboard.press("Escape");
  await button("Chuyển sang giao diện sáng").click();
  await button("Nhật ký").click();
  await dialog().getByRole("tab", { name: "Nhật ký lệnh" }).click();
  await until(async () => (await cells(3)).at(-1), "Mở app");
  await shot("s8-nhat-ky-lenh-sang");
  await dialog().getByRole("tab", { name: "Nhật ký phát" }).click();
  await until(() => dialog().locator("tbody tr").count(), 4);
  await shot("s9-nhat-ky-phat-sang");
});

test("cửa sổ hẹp vẫn dùng được, đang phát thì không đổi máy vMix", async () => {
  await page.keyboard.press("Escape");
  await page.setViewportSize({ width: 700, height: 600 });
  await button("Nhật ký").click();
  const place = await button("Xuất CSV", dialog()).boundingBox();
  assert.ok(place.x + place.width <= 700 && place.y + place.height <= 600, "nút xuất nằm ngoài cửa sổ");
  await shot("s10-hep");
  await page.keyboard.press("Escape");
  await button("Cài đặt").click();
  await tab("vMix");
  assert.equal(await button("Kết nối", dialog()).isDisabled(), true);
  await see("Dừng phát để đổi máy vMix.");
  await shot("s11-cai-dat-hep-sang");
});
