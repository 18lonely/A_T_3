// Thêm cue, sửa ngay trên bảng và GO sớm trên EXE thật, chỉ với vMix giả lập. Cần build trước: npm run build:debug
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";

const HTTP = 24288;
const h = harness({ http: HTTP, cdp: 24333 });
const { see, shot } = h;
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const press = (key) => page.keyboard.press(key);
const type = (text) => page.keyboard.insertText(text);
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const row = (index) => page.locator(".timeline li .cue").nth(index);
const cell = (index, name) => row(index).locator(`[data-cell="${name}"]`);
const editor = () => page.locator(".cell-input");
const cues = async () => (await invoke("plan")).plan.cues;
const names = async () => (await cues()).map((cue) => cue.name);
const state = () => page.locator(".playback").getAttribute("data-state");
const running = () => page.locator("li .cue[data-running] .cue-name").textContent();
/** Bấm vào ô của cue đang chọn. */
const edit = async (index, name) => {
  await row(index).locator(".cue-time").click();
  await cell(index, name).click();
  await editor().waitFor();
};

before(async () => {
  await h.startSim("--no-push");
  await h.startApp();
  page = h.page;
  await invoke("create_plan", { name: "Bản tin", date: "2026-12-30" });
});
after(h.stopAll);

test("Preview ở bên trái, Program ở bên phải", async () => {
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
  const at = (kind) => page.locator(`.onair-cell[data-tally="${kind}"]`).boundingBox();
  const [preview, program] = [await at("preview"), await at("program")];
  assert.equal(preview.y, program.y);
  assert.ok(preview.x + preview.width <= program.x);
});

test("bấm Thêm cue năm lần là có năm cue Chờ GO, không mở hộp thoại", async () => {
  await button("Thêm cue", page.locator(".empty")).click();
  const add = button("Thêm cue", page.locator(".toolbar"));
  for (let count = 1; count < 5; count++) {
    await until(() => page.locator(".timeline li").count(), count);
    await add.click();
  }
  await until(names, ["Cue 1", "Cue 2", "Cue 3", "Cue 4", "Cue 5"]);
  assert.equal(await page.locator("dialog[open]").count(), 0);
  assert.deepEqual((await cues()).map((cue) => cue.after), Array(5).fill("waitGo"));
  // Cue vừa thêm được chọn sẵn, bấm một lần là gõ được.
  await cell(4, "name").click();
  await type("Kết");
  await press("Enter");
  await until(async () => (await names())[4], "Kết");
});

test("bấm lần đầu chỉ chọn cue, phím phát không bị gõ vào ô", async () => {
  await cell(1, "name").click();
  await until(() => row(1).getAttribute("aria-current"), "true");
  assert.equal(await editor().count(), 0);
  await press("g");
  await until(running, "Cue 2");
  await button("Dừng").click();
  await until(state, "idle");
});

test("Enter lưu, Esc bỏ, bấm ra ngoài lưu, Ctrl+Z hoàn tác từng ô", async () => {
  await edit(0, "length");
  await type("1:30");
  await press("Enter");
  await until(() => row(0).locator(".cue-length").innerText(), "01:30");
  await until(() => row(1).locator(".cue-time").innerText(), "19:01:30\n19:06:30");
  assert.equal(await row(0).evaluate((element) => element === document.activeElement), true);

  await edit(0, "name");
  await type("Bỏ đi");
  await press("Escape");
  assert.equal(await editor().count(), 0);
  assert.equal(await cell(0, "name").innerText(), "Cue 1");

  await edit(0, "name");
  await type("Mở màn");
  await row(2).locator(".cue-time").click();
  await until(async () => (await names())[0], "Mở màn");
  await until(() => row(2).getAttribute("aria-current"), "true");
  await press("Control+z");
  await until(async () => (await names())[0], "Cue 1");
  assert.equal((await cues())[0].length, 90);
  await press("Control+y");
  await until(async () => (await names())[0], "Mở màn");
});

test("Tab nhanh qua mọi ô không mất ô nào, Shift+Enter xuống dòng", async () => {
  await edit(1, "length");
  for (const text of ["2", "Phỏng vấn", "Khách mời vào", "Nhắc MC"]) {
    await type(text);
    await press("Tab");
  }
  await type("Mic 2");
  await shot("n1-sua-tren-bang");
  await press("Shift+Enter");
  await type("Đèn trái");
  await press("Tab");
  await until(async () => {
    const { length, name, segment, notes, technicalNotes } = (await cues())[1];
    return [length, name, segment, notes, technicalNotes];
  }, [120, "Phỏng vấn", "Khách mời vào", "Nhắc MC", "Mic 2\nĐèn trái"]);
  assert.equal(await editor().count(), 0);
  await edit(1, "technicalNotes");
  await press("Shift+Tab");
  assert.equal(await editor().getAttribute("aria-label"), "Ghi chú");
  await press("Escape");
});

test("chữ không dùng được thì báo và không lưu", async () => {
  await edit(0, "length");
  await type("abc");
  await press("Enter");
  await see("Chưa đọc được thời lượng này");
  assert.equal(await editor().getAttribute("aria-invalid"), "true");
  await shot("n2-sai-thoi-luong");
  await press("Escape");
  await edit(0, "name");
  await type(" ");
  await row(2).locator(".cue-time").click();
  await see("Nhập tên, không để trống.");
  assert.equal(await editor().count(), 0);
  assert.deepEqual([(await cues())[0].name, (await cues())[0].length], ["Mở màn", 90]);
  const close = button("Đóng", page.locator(".toast"));
  while (await close.count()) await close.first().click();
});

test("chế độ danh sách cũng sửa được, bấm đúp ngoài ô chữ thì mở hộp thoại", async () => {
  await button("Danh sách").click();
  await edit(2, "segment");
  await type("Phóng sự");
  await shot("n3-danh-sach");
  await press("Enter");
  await until(async () => (await cues())[2].segment, "Phóng sự");
  await button("Bảng").click();
  await row(2).locator(".cue-time").dblclick();
  await page.locator("dialog[open]").waitFor();
  await press("Escape");
  await page.locator("dialog[open]").waitFor({ state: "detached" });
});

test("cue Chờ GO đang chạy thì GO sang cue kế ngay, cue tự động tiếp tục thì không", async () => {
  await row(0).locator(".cue-time").click();
  await press("g");
  await until(running, "Mở màn");
  assert.equal(await state(), "running");
  const go = page.locator(".go");
  assert.equal(await go.isEnabled(), true);
  assert.equal(await go.getAttribute("data-ready"), "false", "chưa hết giờ thì chưa xanh");
  await page.waitForTimeout(350);
  await go.dblclick();
  await until(running, "Phỏng vấn");
  // Đang phát vẫn sửa được chữ, và gõ g trong ô không phải là GO.
  await edit(3, "name");
  await page.keyboard.type("gpw");
  await press("Enter");
  await until(async () => (await names())[3], "gpw");
  assert.equal(await running(), "Phỏng vấn");
  await shot("n4-go-som");
  await press("w");
  await until(async () => (await cues())[1].after, "continue");
  await until(() => go.isDisabled(), true);
  await press("g");
  await page.waitForTimeout(200);
  assert.equal(await running(), "Phỏng vấn");
  await press("w");
  await until(() => go.isEnabled(), true);
  await press("p");
  await until(state, "paused");
  assert.equal(await go.isDisabled(), true);
  await button("Dừng").click();
  await until(state, "idle");
});
