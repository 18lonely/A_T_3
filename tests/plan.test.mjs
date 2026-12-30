// Soạn kế hoạch trên EXE thật. Cần build trước: npm run build:debug
import assert from "node:assert/strict";
import { copyFileSync, existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { appFolder, harness, until } from "./app.mjs";
import { closeWindow } from "./win.mjs";

const HTTP = 18188;
const h = harness({ http: HTTP, cdp: 19433, env: { RECMEDIA_DIRECTOR_AUTOSAVE_MS: "300" } });
const { pick, see, shot } = h;
const file = (name) => join(h.folder, name);
let page;

const start = async () => {
  await h.startApp();
  page = h.page;
};
const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const cues = () => page.locator(".timeline li");
const names = () => page.locator(".timeline li .cue-name").allTextContents();
const dialog = () => page.locator("dialog[open]").last();
const menu = async (position, item) => {
  await page.getByRole("button", { name: `Thao tác với cue ${position}`, exact: true }).click();
  await button(item).click();
};
/** Bấm Thêm cue rồi gõ thẳng vào bảng. */
const addCue = async (name, length) => {
  const count = await cues().count();
  await button("Thêm cue", page.locator(".toolbar")).click();
  await until(() => cues().count(), count + 1);
  await cues().last().locator(".cue-length").click();
  await page.keyboard.insertText(length);
  await page.keyboard.press("Tab");
  await page.keyboard.insertText(name);
  await page.keyboard.press("Enter");
};

before(async () => {
  await h.startSim("--no-push");
  await start();
});
after(h.stopAll);

test("tạo kế hoạch, thêm cue, tính giờ qua nửa đêm", async () => {
  await see("Tạo kế hoạch mới, hoặc mở file");
  await shot("p1-man-chao");
  await button("Tạo kế hoạch").click();
  await dialog().getByLabel("Tên kế hoạch").fill("Đêm nhạc 31/12");
  await button("Tạo kế hoạch", dialog()).click();
  await see("Kế hoạch chưa có cue nào");

  await button("Thông tin").click();
  await dialog().getByLabel("Bắt đầu").fill("23:50:00");
  await dialog().getByLabel("Tên cột đầu tiên").fill("Đồ họa");
  await button("Thêm mốc", dialog()).click();
  await dialog().getByPlaceholder("Ví dụ 15:00").fill("15:00 - 15:30, thử âm thanh");
  assert.match(await dialog().getByLabel("Ngày phát").inputValue(), /^\d\d\/\d\d\/\d{4}$/);
  await shot("p2-thong-tin");
  await button("Lưu", dialog()).click();
  await dialog().waitFor({ state: "detached" });

  await button("Thêm cue", page.locator(".toolbar")).click();
  await until(names, ["Cue 1"]);
  await menu(1, "Sửa cue");
  await dialog().getByLabel("Đồ họa").fill("Mở màn");
  await dialog().getByLabel("Thời lượng").fill("15'30");
  await see("Đọc là 15:30");
  assert.equal(await dialog().getByLabel("Chờ GO").isChecked(), true, "cue mới mặc định Chờ GO");
  await dialog().getByLabel("Ngọc lam").check();
  await dialog().getByLabel("Ghi chú", { exact: true }).fill("- Nhắc MC");
  await shot("p3-sua-cue");
  await button("Lưu", dialog()).click();
  await until(() => page.locator(".timeline li .cue-time").allInnerTexts(), ["23:50:00\n00:05:30+1"]);
  await page.locator('.after[data-after="waitGo"]').waitFor();
  await page.locator(".cue-head").getByText("Đồ họa").waitFor();
});

test("đóng trình sửa khi chưa lưu thì hỏi lại", async () => {
  await cues().nth(0).locator(".cue-time").dblclick();
  await dialog().getByLabel("Đồ họa").fill("Sửa dở");
  await page.keyboard.press("Escape");
  await see("Bỏ các thay đổi?");
  await button("Sửa tiếp").click();
  assert.equal(await dialog().getByLabel("Đồ họa").inputValue(), "Sửa dở");
  await page.keyboard.press("Escape");
  await button("Bỏ thay đổi").click();
  await until(names, ["Mở màn"]);
});

test("đổi chỗ, nhân bản, xóa hai lần bấm, hoàn tác", async () => {
  await button("Thông tin").click();
  await dialog().getByLabel("Tên cột đầu tiên").fill("");
  await button("Lưu", dialog()).click();
  await dialog().waitFor({ state: "detached" });
  await addCue("Phỏng vấn", "3");
  await addCue("Kết", "1:00");
  await until(names, ["Mở màn", "Phỏng vấn", "Kết"]);

  await cues().nth(2).locator(".drag").dragTo(cues().nth(0), { targetPosition: { x: 300, y: 4 } });
  await until(names, ["Kết", "Mở màn", "Phỏng vấn"]);
  await page.keyboard.press("Control+z");
  await until(names, ["Mở màn", "Phỏng vấn", "Kết"]);
  await page.locator("li .cue", { hasText: "Kết" }).focus();
  await page.keyboard.press("Alt+ArrowUp");
  await until(names, ["Mở màn", "Kết", "Phỏng vấn"]);

  await menu(1, "Nhân bản");
  await until(names, ["Mở màn", "Mở màn (bản sao)", "Kết", "Phỏng vấn"]);
  await page.getByRole("button", { name: "Thao tác với cue 2", exact: true }).click();
  await button("Xóa cue").click();
  assert.equal(await cues().count(), 4, "bấm một lần chưa xóa");
  await shot("p4-menu");
  await button("Bấm lần nữa để xóa").click();
  await until(names, ["Mở màn", "Kết", "Phỏng vấn"]);
  await button("Hoàn tác", page.locator(".toast")).click();
  await until(names, ["Mở màn", "Mở màn (bản sao)", "Kết", "Phỏng vấn"]);
  await page.keyboard.press("Control+y");
  await until(names, ["Mở màn", "Kết", "Phỏng vấn"]);
});

test("kéo input vào cue và soạn lệnh", async () => {
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  const input = page.locator("li.row", { hasText: "Phóng sự" }).first();
  await input.dragTo(cues().nth(2));
  await cues().nth(2).locator(".item", { hasText: "Cut: Phóng sự" }).waitFor();

  await cues().nth(2).locator(".cue-time").dblclick();
  await dialog().getByRole("tab", { name: "Lệnh (1)" }).click();
  await button("Thêm vào cue", dialog()).click();
  await see("Chọn một input để thêm lệnh này.");
  await dialog().getByLabel("Lệnh", { exact: true }).selectOption("OverlayInput2In");
  await dialog().getByLabel("Tìm input").fill("bang ten");
  await dialog().getByLabel("Tìm input").press("Enter");
  await dialog().locator("code", { hasText: "Function=OverlayInput2In&Input=" }).waitFor();
  assert.equal(await button("Lưu", dialog()).isDisabled(), true, "lệnh đang soạn dở");
  await shot("p5-soan-lenh");
  await button("Thêm vào cue", dialog()).click();
  await dialog().getByRole("tab", { name: "HTTP Request" }).click();
  await dialog().getByLabel("Địa chỉ").fill("đèn/on");
  await button("Thêm vào cue", dialog()).click();
  await see("Nhập địa chỉ bắt đầu bằng http://");
  await dialog().getByLabel("Địa chỉ").fill("http://10.0.0.5/on");
  await button("Thêm vào cue", dialog()).click();
  await dialog().getByRole("tab", { name: "Lệnh (3)" }).waitFor();
  await button("Lưu", dialog()).click();
  await until(() => cues().nth(2).locator(".item").allInnerTexts(), [
    "Cut: Phóng sự · Bóng đá trẻ.mp4",
    "Bật Overlay 2: Bảng tên · Khách mời",
    "HTTP Request: http://10.0.0.5/on",
  ]);
  await shot("p6-timeline");
});

test("lưu, mở lại giống hệt, xuất HTML và CSV", async () => {
  await pick(file("Đêm nhạc.rmplan"));
  await page.keyboard.press("Control+s");
  await page.getByText("Chưa lưu").waitFor({ state: "detached" });
  const before = await page.locator(".timeline").innerText();
  await button("Kế hoạch").click();
  await button("Đóng kế hoạch").click();
  await page.locator(".welcome li", { hasText: "Đêm nhạc.rmplan" }).getByRole("button").first().click();
  await until(names, ["Mở màn", "Kết", "Phỏng vấn"]);
  assert.equal(await page.locator(".timeline").innerText(), before);

  await pick(file("ban-in.html"));
  await button("Xuất").click();
  await button("Xuất HTML").click();
  await see("Đã xuất ban-in.html");
  if (process.env.SHOTS) copyFileSync(file("ban-in.html"), join(process.env.SHOTS, "ban-in.html"));
  const html = readFileSync(file("ban-in.html"), "utf8");
  assert.ok(html.includes("Cut: Phóng sự") && html.includes("15:00 - 15:30, thử âm thanh"));

  await pick(file("bang.csv"));
  await button("Xuất").click();
  await dialog().getByRole("tab", { name: "CSV" }).click();
  await dialog().getByLabel("Lệnh").uncheck();
  await shot("p7-xuat-csv");
  await button("Xuất CSV").click();
  await see("Đã xuất bang.csv");
  const csv = readFileSync(file("bang.csv"));
  assert.deepEqual([...csv.subarray(0, 3)], [0xef, 0xbb, 0xbf]);
  assert.match(csv.toString(), /^\ufeffVT;Bắt đầu;Kết thúc;Thời lượng;Cue;/);
  assert.match(csv.toString(), /00:05:30 \+1/);
});

test("lưu không được thì báo và giữ thay đổi", async () => {
  await page.locator("li .cue", { hasText: "Kết" }).focus();
  await page.keyboard.press("Alt+ArrowUp");
  await pick("Q:\\khong-co\\a.rmplan");
  await page.keyboard.press("Control+Shift+s");
  await see("Không lưu được a.rmplan");
  await see("Chưa lưu");
  await shot("p8-loi-luu");
  await button("Đóng", page.locator('.toast[data-tone="error"]')).click();
});

test("tắt ngang rồi mở lại thì khôi phục được", async () => {
  await until(() => existsSync(file("autosave.json")), true);
  await h.killApp();
  await start();
  await see("Có phần chưa lưu của “Đêm nhạc 31/12”");
  await shot("p9-khoi-phuc");
  await button("Khôi phục").click();
  await until(names, ["Kết", "Mở màn", "Phỏng vấn"]);
  await see("Chưa lưu");
  await page.keyboard.press("Control+s");
  await page.getByText("Chưa lưu").waitFor({ state: "detached" });
  await until(() => existsSync(file("autosave.json")), false);
});

test("nhập .dplan, hiện biên bản, không đụng file gốc", async () => {
  const source = join(import.meta.dirname, "../crates/plan-store/tests/data/day-du.dplan");
  copyFileSync(source, file("cu.dplan"));
  await pick(file("cu.dplan"));
  await page.keyboard.press("Control+o");
  await see("Đã nhập cu.dplan");
  await see("3 cue, 10 lệnh");
  await shot("p10-bien-ban");
  await button("Đóng", dialog().locator(".dialog-actions")).click();
  await until(names, ["Mở màn", "Ca sĩ 1", "Cue 3"]);
  await page.locator(".item b", { hasText: "CHỜ INPUT" }).first().waitFor();
  await shot("p11-da-nhap");
  const overflowing = await page.locator(".item").evaluateAll((items) =>
    items
      .filter((item) => item.getBoundingClientRect().right > item.closest(".cue-segment").getBoundingClientRect().right + 1)
      .map((item) => item.textContent),
  );
  assert.deepEqual(overflowing, []);
  await button("Danh sách").click();
  await shot("p12-danh-sach");
  await button("Chuyển sang giao diện sáng").click();
  await shot("p14-giao-dien-sang");
  await button("Chuyển sang giao diện tối").click();
  await button("Bảng").click();
  assert.equal(readFileSync(file("cu.dplan"), "utf8"), readFileSync(source, "utf8"));
});

test("menu có hướng dẫn sử dụng, file nằm cạnh app, không mở được thì báo", async () => {
  const manual = readFileSync(join(appFolder, "Huong-dan-su-dung.html"), "utf8");
  assert.match(manual, /<h1>Hướng dẫn sử dụng RecMedia Director<\/h1>/);
  // Không mở trình duyệt thật: trả lời thay cho lõi, lần đầu được, lần sau hỏng.
  await page.evaluate(() => {
    window.manual = 0;
    const real = window.fetch;
    window.fetch = (url, init) => {
      if (!/ipc\.localhost\/open_manual/.test(String(url))) return real(url, init);
      const failed = ++window.manual > 1;
      const headers = { "Content-Type": "application/json", "Tauri-Response": failed ? "error" : "ok" };
      return Promise.resolve(new Response(failed ? '"thiếu"' : "null", { headers }));
    };
  });
  const open = async () => {
    await button("Kế hoạch").click();
    await button("Hướng dẫn sử dụng").click();
  };
  await open();
  await until(() => page.evaluate(() => window.manual), 1);
  assert.equal(await page.getByText("Chưa mở được hướng dẫn sử dụng").count(), 0);
  await open();
  await see("Chưa mở được hướng dẫn sử dụng");
  await button("Đóng", page.locator(".toast")).first().click();
});

test("đóng cửa sổ khi chưa lưu thì hỏi", async () => {
  // Đóng bằng thông điệp của Windows, đúng như người dùng bấm nút X.
  await closeWindow(h.app.pid);
  await see("trước khi đóng?");
  await shot("p13-dong-app");
  const exited = new Promise((ok) => h.app.once("exit", ok));
  // App có thể thoát trước khi Playwright kịp xác nhận cú bấm.
  await button("Không lưu").click().catch((error) => assert.match(error.message, /has been closed/));
  await exited;
  assert.equal(existsSync(file("autosave.json")), false);
});
