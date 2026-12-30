// Replay nhanh và bàn replay trên EXE thật, chỉ với vMix giả lập.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";

const HTTP = 19388;
const PUSH = 19389;
const h = harness({ http: HTTP, cdp: 20633, push: PUSH });
const { shot, see } = h;
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const panel = () => page.getByRole("complementary", { name: "Replay" });
const quick = (name, seconds) => button(`Phát lại ${name}, ${seconds} giây vừa qua`);
let read = 0;
const commands = async () => {
  const text = await (await fetch(`http://127.0.0.1:${HTTP}/_commands`)).text();
  const lines = text.split("\n").filter((line) => line && !line.includes("SnapshotInput"));
  return lines.map((line) => line.replace(/^\d+ Function=/, "")).slice(read);
};
const sent = async (...expected) => {
  await until(commands, expected);
  read += expected.length;
};
const nothingSent = async () => {
  await page.waitForTimeout(400);
  assert.deepEqual(await commands(), []);
};
const connect = async () => {
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
  await until(async () => (await invoke("connection")).liveTally, true);
};

before(async () => {
  await h.startSim("--push-port", PUSH);
  await h.startApp();
  page = h.page;
  await connect();
  await button("Replay").click();
});
after(h.stopAll);

test("vMix 29: chỉ có replay nhanh, và khóa khi chưa ghi", async () => {
  await panel().getByText("Bàn replay đầy đủ cần vMix 30. Đang nối vMix 29.0.0.48.").waitFor();
  await panel().getByText("Chưa ghi replay. Bật ghi replay trước").waitFor();
  assert.equal(await quick("Camera 1", 5).isDisabled(), true);
  assert.equal(await page.locator(".desk").count(), 0);
  await page.keyboard.press(",");
  await see("Lệnh replay chưa chạy được");
  await nothingSent();
  await button("Đóng", page.locator(".toast")).click();
});

test("ghi replay, đặt tên camera, một chạm phát lại", async () => {
  await invoke("create_plan", { name: "Bóng đá", date: "2026-12-28" });
  await button("Camera và thời gian replay").click();
  await dialog().getByLabel("Ba mốc thời gian").selectOption("quick");
  await dialog().getByLabel("Số camera").selectOption("3");
  await dialog().getByLabel("Camera 2").fill("Khung thành");
  await shot("r1-dat-ten");
  await button("Lưu", dialog()).click();

  await panel().getByRole("button", { name: /^REPLAY REC/ }).click();
  await page.waitForTimeout(450);
  await button("Bắt đầu ghi replay").click();
  await sent("ReplayStartRecording");
  await panel().getByRole("button", { name: "REPLAY REC: Đang ghi" }).waitFor();
  // Bấm đúp cũng chỉ phát một lần.
  await quick("Khung thành", 10).dblclick();
  await sent("ReplayACamera2", "ReplayMarkInOutLive&Value=10", "ReplayPlayLastEventToOutput&Channel=A");
  await nothingSent();
  await shot("r2-replay-nhanh");
});

test("phím , . / và Esc, theo phím vật lý, nhường ô nhập và hộp thoại", async () => {
  await page.keyboard.press("Comma");
  await sent("ReplayACamera2", "ReplayMarkInOutLive&Value=3", "ReplayPlayLastEventToOutput&Channel=A");
  await button("Camera 3").click();
  await page.keyboard.press("Slash");
  await sent("ReplayACamera3", "ReplayMarkInOutLive&Value=10", "ReplayPlayLastEventToOutput&Channel=A");
  await page.keyboard.press("Escape");
  await sent("ReplayStopEvents");

  const field = page.getByPlaceholder("Tìm input theo tên, số hoặc loại");
  await field.click();
  await page.keyboard.type("a,b.c/");
  await page.keyboard.press("Escape");
  await button("Kế hoạch").click();
  await page.keyboard.press("Escape");
  await button("Thông tin").click();
  // Hộp mở ra với con trỏ trong ô tên. Rời ô đó để kiểm riêng việc hộp thoại chặn phím tắt.
  await button("Đóng", dialog()).focus();
  await page.keyboard.press("Period");
  await button("Hủy", dialog()).click();
  await nothingSent();
  // Đóng bảng Replay thì các phím này không còn tác dụng.
  await button("Replay").click();
  await page.keyboard.press("Period");
  await page.keyboard.press("Escape");
  await nothingSent();
  await button("Replay").click();
});

test("nhật ký ghi replay nhanh thành một dòng có đủ ba lệnh", async () => {
  const [, days] = await invoke("log_days");
  const { rows } = await invoke("log_commands", { day: days[0], after: 0 });
  const row = rows.find((row) => row.function === "QuickReplay");
  assert.deepEqual([row.item, row.source, row.outcome], ["Khung thành · 10 s", "app", "done"]);
  assert.equal(
    row.request,
    "Function=ReplayACamera2 → Function=ReplayMarkInOutLive&Value=10 → Function=ReplayPlayLastEventToOutput&Channel=A",
  );
});

test("vMix 30: bàn replay điều khiển kênh, góc, tốc độ và theo trạng thái thật", async () => {
  await h.stopSim();
  await page.locator('.chip[data-phase="retrying"]').waitFor({ timeout: 15000 });
  await h.startSim("--push-port", PUSH, "--version", "30.0.0.12");
  read = 0;
  await page.locator('.chip[data-phase="connected"]').waitFor({ timeout: 15000 });
  await until(async () => (await invoke("connection")).liveTally, true);
  const desk = page.locator(".desk");
  await desk.waitFor();
  await button("vMix").click();
  await button("B", desk).click();
  await sent("ReplaySelectChannelB");
  await until(() => button("B", desk).getAttribute("aria-pressed"), "true");
  await desk.getByRole("button", { name: "3", exact: true }).click();
  await sent("ReplayCamera3");
  await button("50%", desk).click();
  await sent("ReplaySetSpeed&Value=0.5");
  await button("Nhanh thêm 5%", desk).click();
  await sent("ReplaySetSpeed&Value=0.55");
  await desk.locator('.screen-row[data-active="true"]', { hasText: "55%" }).waitFor();
  await button("Bật/tắt Quad View", desk).click();
  await sent("ReplayQuadModeOn");
  await until(() => button("Bật/tắt Quad View", desk).getAttribute("aria-pressed"), "true");
  const clock = () => desk.locator('.screen-row[data-active="true"] time').innerText();
  const first = await clock();
  assert.match(first, /^\d\d:\d\d:\d\d\.\d\d$/);
  await page.waitForFunction((old) => document.querySelector('.screen-row[data-active="true"] time').textContent !== old, first);
  await h.call("Function=ReplaySelectChannelAB");
  await until(() => button("A+B", desk).getAttribute("aria-pressed"), "true");
  await shot("r3-ban-replay-toi");
});

test("jog gộp các khung, thả shuttle thì tạm dừng", async () => {
  await h.call("Function=ReplaySetSpeed&Value=0.55");
  read = (await commands()).length + read;
  const jog = page.getByRole("slider", { name: /^Kéo ngang/ });
  await jog.scrollIntoViewIfNeeded();
  const box = await jog.boundingBox();
  await page.mouse.move(box.x + 100, box.y + 10);
  await page.mouse.down();
  for (let x = 1; x <= 120; x++) await page.mouse.move(box.x + 100 + x, box.y + 10);
  await page.mouse.up();
  const frames = async () => {
    const all = await commands();
    assert.ok(all.every((line) => line.startsWith("ReplayJumpFrames&Value=")), all.join());
    return all.reduce((sum, line) => sum + Number(line.split("=")[1]), 0);
  };
  await until(frames, 12);
  read += (await commands()).length;

  const shuttle = page.getByRole("slider", { name: /^Kéo khỏi giữa/ });
  await shuttle.scrollIntoViewIfNeeded();
  const rail = await shuttle.boundingBox();
  const middle = rail.x + rail.width / 2;
  await page.mouse.move(middle, rail.y + 10);
  await page.mouse.down();
  await page.mouse.move(rail.x + rail.width - 2, rail.y + 10);
  await sent("ReplayFastForward&Value=10");
  await page.waitForTimeout(1300);
  assert.deepEqual(await commands(), [], "đang giữ thì không gửi lặp, và không tự thả");
  await page.mouse.up();
  await sent("ReplayPause", "ReplaySetSpeed&Value=0.55");
  assert.equal(await shuttle.getAttribute("aria-valuenow"), "0");
});

test("nền sáng, mở cả ba bảng", async () => {
  await button("Chuyển sang giao diện sáng").click();
  await shot("r4-ban-replay-sang");
  await button("Mixer").click();
  await button("vMix").click();
  await shot("r5-ba-bang");
  // Ba bảng xếp chồng thì cuộn được, không đè lên nhau.
  const boxes = await page.locator(".sides > .side").evaluateAll((all) => all.map((el) => el.getBoundingClientRect().toJSON()));
  assert.equal(boxes.length, 3);
  for (const box of boxes) assert.ok(box.height >= 270, `${box.height}`);
});
