// Kết nối và danh sách input trên EXE thật. Cần build trước: npm run build:debug
// Dùng cổng 8099 của vMix, nên phải tắt vMix trên máy này trước khi chạy.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { harness } from "./app.mjs";

const HTTP = 18088;
const h = harness({ http: HTTP, cdp: 19333, push: 8099 });
const { call, see, shot, startApp, startSim } = h;
let page;

before(async () => {
  await startApp();
  page = h.page;
});
after(h.stopAll);

test("lần đầu mở app hiện màn hình kết nối", async () => {
  await see("Kết nối vMix");
  await page.evaluate(() => document.fonts.ready);
  const loaded = await page.evaluate(() =>
    [...document.fonts].filter((f) => f.status === "loaded").map((f) => f.family.replaceAll('"', "")),
  );
  assert.ok(loaded.includes("Roboto Variable"), `font đã nạp: ${loaded}`);
  await shot("1-ket-noi");
});

test("báo lỗi địa chỉ sai và máy không có vMix", async () => {
  const host = page.getByLabel("Địa chỉ máy vMix");
  await host.fill("192.168.1");
  await page.getByRole("button", { name: "Kết nối", exact: true }).click();
  await see("Địa chỉ chưa đúng");
  await host.fill(`127.0.0.1:${HTTP}`);
  await page.getByRole("button", { name: "Kết nối", exact: true }).click();
  await see(`Không kết nối được vMix ở 127.0.0.1:${HTTP}`);
  await page.locator(".chip").getByText("Chưa kết nối được").waitFor();
  await shot("2-loi");
  await page.getByRole("button", { name: "Hủy" }).click();
});

test("nối được thì hiện danh sách input", async () => {
  await startSim();
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await page.getByRole("button", { name: "Kết nối", exact: true }).click();
  await see("Tally tức thời");
  assert.equal(await page.locator("li.row").count(), 22);
  await shot("3-danh-sach");
});

test("tally đổi theo vMix", async () => {
  const program = page.locator('.onair-cell[data-tally="program"]');
  await call("Function=PreviewInput&Input=7");
  await page.locator('li.row[data-tally="preview"]', { hasText: "Phóng sự" }).waitFor();
  const started = performance.now();
  await call("Function=Cut");
  await program.getByText("Phóng sự").waitFor();
  console.log(`# Cut → màn hình: ${Math.round(performance.now() - started)} ms (gồm cả thời gian đo)`);
  await call("Function=OverlayInput2In&Input=14");
  await page.locator("li.row", { hasText: "Bảng tên" }).getByTitle("Overlay 2").waitFor();
  await call("Function=StartRecording");
  await page.locator(".statusbar").getByText("REC").waitFor();
  // Input ở cuối danh sách lên sóng cũng không được làm cả trang cuộn, vì thanh phát sẽ trôi mất.
  await call("Function=PreviewInput&Input=22");
  await page.locator('li.row[data-tally="preview"]').last().waitFor();
  assert.deepEqual(await page.evaluate(() => [document.documentElement.scrollHeight - innerHeight, document.documentElement.scrollWidth - innerWidth]), [0, 0]);
  await shot("4-tally");
});

test("tìm không dấu, thu nhóm", async () => {
  await page.getByLabel("Tìm input").fill("bong da");
  await page.waitForFunction(() => document.querySelectorAll("li.row").length === 1);
  await page.getByLabel("Tìm input").press("Escape");
  await page.getByRole("button", { name: "Thu tất cả" }).click();
  assert.equal(await page.locator("li.row").count(), 0);
  await page.locator(".group .tag", { hasText: "Program" }).first().waitFor();
  await shot("5-thu-nhom");
  await page.getByRole("button", { name: "Mở tất cả" }).click();
});

test("mất kết nối giữ danh sách, rồi tự nối lại", async () => {
  await h.stopSim();
  await see("Mất kết nối vMix lúc");
  assert.equal(await page.locator(".outputs").isVisible(), false, "không báo REC khi đã mất kết nối");
  assert.equal(await page.locator("li.row").count(), 22);
  await shot("6-mat-ket-noi");
  await startSim("--no-push", "--inputs", 200);
  // App cũng tự thử lại theo chu kỳ, nên trên máy bận nó có thể nối xong trước khi kịp bấm.
  const back = page.locator('.chip[data-phase="connected"]').waitFor({ timeout: 15000 });
  await Promise.race([page.getByRole("button", { name: "Thử lại ngay" }).click({ timeout: 15000 }).catch(() => back), back]);
  await see("Tally cập nhật mỗi giây");
  await see("200 input");
});

test("nhớ giao diện sáng và máy vMix khi mở lại", async () => {
  await page.getByRole("button", { name: "Chuyển sang giao diện sáng" }).click();
  await h.killApp();
  await startApp();
  page = h.page;
  await see("200 input");
  assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), "light");
  await shot("7-giao-dien-sang");
});
