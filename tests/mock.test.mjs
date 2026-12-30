// Ảnh thu nhỏ, Mock Mode và nối kế hoạch con trên EXE thật. Cần build trước: npm run build:debug
import assert from "node:assert/strict";
import { copyFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";

const HTTP = 18388;
const THUMBS = 18398;
const h = harness({ http: HTTP, cdp: 19633 });
const { pick, see, shot } = h;
const file = (name) => join(h.folder, name);
const simArgs = ["--no-push", "--thumb-port", THUMBS];
let page;

const start = async () => {
  await h.startApp();
  page = h.page;
};
const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const names = () => page.locator(".timeline li .cue-name").allTextContents();
/** Số ảnh thật sự vẽ ra được, không tính ảnh hỏng. */
const drawn = (scope) =>
  page.locator(`${scope} img.thumb`).evaluateAll((all) => all.filter((i) => i.complete && i.naturalWidth > 0).length);
const box = async (locator) => {
  const { width, height } = await locator.boundingBox();
  return [Math.round(width), Math.round(height)];
};
const option = async (name) => {
  await button("Tùy chọn bảng vMix").click();
  await button(name).click();
};
/** App chỉ được đọc trạng thái và ảnh, chưa được gửi lệnh nào (kể cả bắt chụp lại ảnh). */
const assertReadOnly = async () => {
  const requests = await h.requests();
  assert.ok(requests.includes("GET /api"), requests);
  assert.doesNotMatch(requests, /function|regen/i);
};

before(async () => {
  writeFileSync(file("settings.toml"), `[thumbs]\nport = ${THUMBS}\n`);
  await h.startSim(...simArgs);
  await start();
});
after(h.stopAll);

test("nối vMix thì có ảnh ở bảng input, đổi được cỡ", async () => {
  await see("Không có vMix ở đây?");
  await shot("m1-ket-noi");
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await until(() => page.locator(".inputs img.thumb").count(), 19);
  await until(() => drawn(".inputs").then((n) => n >= 10), true);
  const first = page.locator(".inputs img.thumb").first();
  assert.deepEqual(await box(first), [43, 24]);
  await shot("m2-anh-nho");
  await option("Vừa (M)");
  await until(() => box(first), [80, 45]);
  await shot("m3-anh-vua");
  await option("Lớn (L)");
  await until(() => box(first), [112, 63]);
  await shot("m4-anh-lon");
  await option("Nhỏ (S)");
});

test("làm mới một ảnh không đụng ảnh khác", async () => {
  const sources = () => page.locator(".inputs img.thumb").evaluateAll((all) => all.map((i) => i.src));
  const before = await sources();
  // Máy chủ ảnh tự chụp lại, app chưa biết cho tới khi hỏi.
  await fetch(`http://127.0.0.1:${THUMBS}/_retake`);
  await page.getByRole("button", { name: "Làm mới ảnh của “Cam 1 · Toàn cảnh”" }).click();
  await until(async () => (await sources()).filter((src, i) => src !== before[i]).length, 1);
  await option("Làm mới toàn bộ ảnh");
  await until(async () => (await sources()).filter((src, i) => src !== before[i]).length, 19);
});

test("nút lệnh trong timeline có ảnh, lưu kèm trong file và bản HTML", async () => {
  await button("Tạo kế hoạch").click();
  await dialog().getByLabel("Tên kế hoạch").fill("Đêm nhạc");
  await button("Tạo kế hoạch", dialog()).click();
  for (const name of ["Cam 1 · Toàn cảnh", "Phóng sự · Bóng đá trẻ.mp4"]) {
    await page.locator("li.row", { hasText: name }).dragTo(page.locator(".timeline"), { targetPosition: { x: 300, y: 300 } });
    await page.locator(".cue-name", { hasText: name }).waitFor();
  }
  await until(() => drawn(".timeline"), 2);
  await button("Vừa (M)").click();
  await until(() => box(page.locator(".timeline img.thumb").first()), [80, 45]);
  await shot("m5-timeline-vua");
  await button("Lớn (L)").click();
  await shot("m6-timeline-lon");
  await button("Danh sách").click();
  await until(() => box(page.locator(".timeline img.thumb").first()), [46, 26]);
  await button("Bảng").click();
  await button("Nhỏ (S)").click();

  await page.locator("li .cue", { hasText: "Cam 1" }).first().locator(".cue-time").dblclick();
  await dialog().getByRole("tab", { name: "Lệnh (1)" }).click();
  await page.locator(".command-name img.thumb").waitFor();
  await page.locator(".command-name").click();
  const chosen = page.locator('dialog .input-list [aria-selected="true"]');
  await chosen.locator("img.thumb").waitFor();
  const list = dialog().getByRole("listbox", { name: "Input" });
  await list.press("End");
  await list.press("Home");
  await list.press("ArrowDown");
  await until(() => chosen.locator("b").innerText(), "2");
  await list.press("ArrowUp");
  await until(() => chosen.locator("b").innerText(), "1");
  await shot("m7-trinh-sua");
  await button("Hủy", dialog().locator("> footer")).click();

  await pick(file("Đêm nhạc.rmplan"));
  await page.keyboard.press("Control+s");
  await page.getByText("Chưa lưu").waitFor({ state: "detached" });
  await pick(file("co-anh.html"));
  await button("Xuất").click();
  await shot("m8-xuat-html");
  await button("Xuất HTML").click();
  await see("Đã xuất co-anh.html");
  if (process.env.SHOTS) copyFileSync(file("co-anh.html"), join(process.env.SHOTS, "co-anh.html"));
  const html = readFileSync(file("co-anh.html"), "utf8");
  assert.equal(html.match(/data:image\/jpeg/g).length, 2);
  assert.equal(html.match(/class="picture p\d"/g).length, 2);
});

test("lưu mock kèm ảnh", async () => {
  await pick(file("truong-quay.rmmock"));
  await option("Lưu trạng thái làm mock…");
  await see("Đã lưu truong-quay.rmmock");
  // 19 input có hình và 5 mục của Video List.
  await see("Kèm 24 ảnh thu nhỏ");
  await assertReadOnly();
});

test("Mock Mode soạn được khi không có vMix, không gửi gì ra mạng", async () => {
  await option("Tải mock…");
  await page.locator(".chip", { hasText: "MOCK MODE" }).waitFor();
  await see("Đang soạn với truong-quay.rmmock");
  await until(() => page.locator("li.row").count(), 22);
  await until(() => drawn(".inputs").then((n) => n >= 10), true);
  assert.equal(await page.locator('li.row:not([data-tally="off"])').count(), 0, "không báo có hình đang lên sóng");
  await new Promise((ok) => setTimeout(ok, 500));
  const before = await h.requests();

  await page.locator("li.row", { hasText: "Bảng tên" }).dragTo(page.locator(".timeline li").first());
  await page.locator(".item", { hasText: "Cut: Bảng tên" }).waitFor();
  await shot("m9-mock-mode");
  await new Promise((ok) => setTimeout(ok, 1500));
  assert.equal(await h.requests(), before);
});

test("mở lại app vẫn ở Mock Mode", async () => {
  await page.keyboard.press("Control+s");
  await page.getByText("Chưa lưu").waitFor({ state: "detached" });
  await h.killApp();
  const before = await h.requests();
  await start();
  await page.locator(".chip", { hasText: "MOCK MODE" }).waitFor();
  await page.locator(".welcome li", { hasText: "Đêm nhạc.rmplan" }).getByRole("button").first().click();
  await until(() => drawn(".timeline"), 3);
  assert.equal(await h.requests(), before);
});

test("nối kế hoạch con vào giữa", async () => {
  await page.keyboard.press("Control+Shift+o");
  // Hộp thoại chọn file đã bị hủy thì không có gì xảy ra.
  assert.equal(await page.locator("dialog[open]").count(), 0);
  writeFileSync(file("rong.dplan"), "name: Rỗng\ncues: []\n");
  await pick(file("rong.dplan"));
  await page.keyboard.press("Control+Shift+o");
  await see("rong.dplan không có cue nào");
  await button("Đóng", page.locator('.toast[data-tone="error"]')).click();

  copyFileSync(join(import.meta.dirname, "../crates/plan-store/tests/data/day-du.dplan"), file("tiet-muc.dplan"));
  await pick(file("tiet-muc.dplan"));
  await page.locator("li .cue", { hasText: "Cam 1" }).first().locator(".cue-name").click();
  await button("Kế hoạch").click();
  await page.getByRole("button", { name: "Nối kế hoạch con…" }).click();
  await see("“Đêm nhạc cuối năm” có 3 cue, dài 17:30");
  await see("Cue mới: 2–4");
  const place = dialog().getByLabel("Chèn sau cue");
  await place.selectOption({ index: 0 });
  await see("Cue mới: 1–3");
  await place.selectOption({ index: 1 });
  await shot("m10-noi-ke-hoach-con");
  await button("Nối 3 cue", dialog()).click();
  const video = "Phóng sự · Bóng đá trẻ.mp4";
  await until(names, ["Cam 1 · Toàn cảnh", "Mở màn", "Ca sĩ 1", "Cue 3", video]);
  await see("Đã nối 3 cue");
  await shot("m11-da-noi");
  await button("Hoàn tác", page.locator(".toast")).click();
  await until(names, ["Cam 1 · Toàn cảnh", video]);
  await page.keyboard.press("Control+y");
  await until(names, ["Cam 1 · Toàn cảnh", "Mở màn", "Ca sĩ 1", "Cue 3", video]);
});

test("rời Mock Mode thì liệt kê cue thiếu input", async () => {
  await button("Bật chế độ trực tiếp").click();
  await page.locator(".chip", { hasText: "127.0.0.1" }).waitFor();
  await see("Các cue này dùng input mà vMix đang nối không có");
  assert.equal(await dialog().locator(".waiting-cues li").count(), 2);
  await button("Quét lại input", dialog()).click();
  await see("Đã quét lại lúc");
  await shot("m12-cho-input");
  await dialog().getByRole("button", { name: /Ca sĩ 1/ }).click();
  await page.locator('li .cue[aria-current="true"]', { hasText: "Ca sĩ 1" }).waitFor();
  await button("2 cue chờ input").waitFor();
  await assertReadOnly();
});

test("không có máy chủ ảnh thì gợi ý một lần, và hỏi trước khi lưu mock", async () => {
  await page.keyboard.press("Control+s");
  await button("Máy vMix đang nối").click();
  await button("Ngắt kết nối vMix").click();
  await h.stopSim();
  await h.startSim("--no-push", "--as-real");
  await button("Kết nối").click();
  await see("Chưa lấy được ảnh từ vMix");
  await button("Chuyển sang giao diện sáng").click();
  await shot("m13-goi-y-may-chu-anh");
  await button("Không nhắc nữa").click();
  // Ảnh nằm trong file kế hoạch vẫn hiện.
  await until(() => drawn(".timeline"), 4);
  await pick(file("khong-anh.rmmock"));
  await option("Lưu trạng thái làm mock…");
  await see("Lưu mock không có ảnh?");
  assert.equal(existsSync(file("khong-anh.rmmock")), false);
  await button("Lưu không kèm ảnh").click();
  await see("Đã lưu khong-anh.rmmock");
});

test("file mock hỏng thì báo và giữ kết nối", async () => {
  writeFileSync(file("hong.rmmock"), "không phải zip");
  await pick(file("hong.rmmock"));
  await option("Tải mock…");
  await see("Không mở được hong.rmmock");
  await see("File không phải mock hoặc đã hỏng");
  await page.locator(".chip", { hasText: "127.0.0.1" }).waitFor();
  await assertReadOnly();
});
