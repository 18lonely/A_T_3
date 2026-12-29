// Ảnh và thời lượng từng mục của Video List trên EXE thật, chỉ với vMix giả lập.
import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";

const HTTP = 18888;
const PUSH = 18889;
const THUMBS = 18898;
const h = harness({ http: HTTP, cdp: 20133, push: PUSH });
const { see, shot, pick } = h;
const LIST = "5e1f0000-0000-4000-8000-000000000008";
const file = (name) => join(h.folder, name);
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const input = (number) => page.locator("li.row").filter({ has: page.locator(`.number:text-is("${number}")`) });
const items = () => page.locator(".list-item");
const item = (number) => page.locator(`.list-item[data-item-number="${number}"]`);
const times = () => items().locator(".time").allInnerTexts();
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const plan = async () => (await invoke("plan")).plan;
/** Lý do lõi từ chối quét, hỏi thẳng lõi chứ không qua nút đã bị khóa. */
const refusal = () =>
  page.evaluate((key) => window.__TAURI_INTERNALS__.invoke("scan_list", { key, from: 1, to: 5 }).then(() => null, (error) => error), LIST);
const closeToast = () => button("Đóng", page.locator(".toast")).first().click();
const itemMenu = async (number, name) => {
  await button(`Thao tác với mục ${number}`).click();
  return button(name, page.locator(".menu:popover-open"));
};
/** Lệnh vMix giả lập nhận thêm từ lần gọi trước, không kể lệnh chụp ảnh. */
let read = 0;
const commands = async () => {
  const text = await (await fetch(`http://127.0.0.1:${HTTP}/_commands`)).text();
  const lines = text.split("\n").filter((line) => line && !line.includes("SnapshotInput"));
  return lines.map((line) => line.replace(/^\d+ Function=/, "").replaceAll(LIST, "#8")).slice(read);
};
const sent = async (...expected) => {
  await until(commands, expected);
  read += expected.length;
};
const nothingSent = async () => {
  await page.waitForTimeout(300);
  assert.deepEqual(await commands(), []);
};
const drawn = () =>
  page.locator(".list-item img.thumb").evaluateAll((all) => all.filter((i) => i.complete && i.naturalWidth > 0).map((i) => i.src));
const connect = async () => {
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
};

before(async () => {
  // Cổng ảnh chưa có ai nghe, để thử cách quét qua vMix trước.
  writeFileSync(file("settings.toml"), "[thumbs]\nport = 18899\n");
  await h.startSim("--push-port", PUSH);
  await h.startApp();
  page = h.page;
  await invoke("create_plan", { name: "Quảng cáo", date: "2026-12-28" });
  await connect();
});
after(h.stopAll);

test("mở danh sách: thấy từng mục, chỉ biết thời lượng của mục đang chọn", async () => {
  await input(8).locator(".list-toggle").click();
  await until(() => items().count(), 5);
  await until(times, ["01:30", "–", "–", "–", "–"]);
  assert.equal(await item(1).getByRole("img", { name: "Đang chọn trong vMix" }).count(), 1);
  assert.equal(await item(2).locator(".name").innerText(), "TVC Xe điện.mp4");
  // Chờ app biết là không có máy chủ ảnh.
  await until(() => page.locator(".inputs img.thumb").count().then((n) => n > 0), true);
  await shot("l1-chua-quet");
});

test("quét một mục, rồi từ một mục đến cuối: có thời lượng và ảnh, trả về mục cũ", async () => {
  await (await itemMenu(2, "Quét mục này")).click();
  await see("Đã quét 1 mục");
  await sent("SelectIndex&Input=#8&Value=2", "SelectIndex&Input=#8&Value=1");
  await until(times, ["01:30", "00:30", "–", "–", "–"]);
  await closeToast();
  await (await itemMenu(3, "Quét từ mục này đến cuối")).click();
  await page.getByText(/^Đang quét \d\/3$/).waitFor();
  await shot("l2-dang-quet");
  await see("Đã quét 3 mục");
  await until(times, ["01:30", "00:30", "00:15", "00:45", "00:20"]);
  await see("Tổng 03:20");
  await sent(...[3, 4, 5, 1].map((n) => `SelectIndex&Input=#8&Value=${n}`));
  await closeToast();
  // Không có máy chủ ảnh thì ảnh được chụp ngay trong lúc quét.
  await until(async () => new Set(await drawn()).size, 4);
  await shot("l3-da-quet-toi");
});

test("dừng quét giữa chừng thì danh sách về mục cũ", async () => {
  await button("Quét cả danh sách").click();
  await button("Dừng quét").click();
  await see("Đã dừng quét “Quảng cáo giữa giờ”");
  await until(async () => (await commands()).at(-1), "SelectIndex&Input=#8&Value=1");
  read += (await commands()).length;
  await closeToast();
});

test("kéo một mục vào cue: đúng khóa, đúng mục, đúng thời lượng", async () => {
  await item(3).dragTo(page.locator(".timeline"), { targetPosition: { x: 300, y: 300 } });
  await page.locator(".cue-name", { hasText: "TVC Nước giải khát.mp4" }).waitFor();
  // Thêm mục khác vào cue đang chọn bằng nút.
  await button("Thêm mục 2 vào cue đang chọn").click();
  await until(async () => (await plan()).cues[0].items.length, 2);
  const [first, second] = (await plan()).cues[0].items;
  assert.deepEqual([first.function, first.input.key, first.params, first.holdMs], ["SelectIndex", LIST, { Value: "3", Transition: "Cut" }, 15_000]);
  assert.deepEqual([second.params.Value, second.holdMs, second.label], ["2", 30_000, "TVC Xe điện.mp4"]);

  // Hai nút lệnh cùng một input nhưng mỗi nút hiện ảnh của đúng mục.
  const pictures = () => page.locator(".timeline .item img.thumb").evaluateAll((all) => new Set(all.map((i) => i.src)).size);
  await until(pictures, 2);
  await see("Lên mục: TVC Nước giải khát.mp4");
  await shot("l4a-nut-lenh");

  // Trong trình tạo lệnh chọn mục theo tên, thời lượng đổi theo.
  await page.locator("li .cue [data-item]").first().click({ button: "right" });
  await button("Sửa lệnh…").click();
  const choice = dialog().getByLabel("Mục trong Video List");
  assert.equal(await choice.locator("option:checked").innerText(), "3. TVC Nước giải khát.mp4 · 00:15");
  await choice.selectOption("4");
  assert.equal(await dialog().getByLabel("Chữ trên nút").inputValue(), "Trailer phim cuối tuần.mp4");
  assert.equal(await dialog().getByLabel("Giữ trong").inputValue(), "00:45");
  await shot("l4-trinh-tao-lenh");
  await dialog().getByRole("button", { name: "Đóng" }).first().click();
  await button("Bỏ thay đổi", dialog()).click();
  await nothingSent();

  await page.locator("li .cue [data-item]").first().click();
  await sent("SelectIndex&Input=#8&Value=3", "Cut&Input=#8");
});

test("danh sách đang lên sóng hoặc đang phát thì không quét, có nói lý do", async () => {
  await input(8).and(page.locator('[data-tally="program"]')).waitFor();
  const scan = button("Quét cả danh sách");
  await until(() => scan.isDisabled(), true);
  assert.match(await scan.getAttribute("title"), /Danh sách này đang lên sóng/);
  await h.call("Function=CutDirect&Input=1");
  read += 1;
  await until(() => scan.isDisabled(), false);
  await invoke("play", { from: null });
  await until(() => scan.isDisabled(), true);
  assert.match(await scan.getAttribute("title"), /Đang phát chương trình/);
  await button("Thao tác với mục 1").click();
  await page.locator(".menu:popover-open h4", { hasText: "Đang phát chương trình" }).waitFor();
  await page.keyboard.press("Escape");
  assert.equal(await refusal(), "playing");
  await invoke("stop");
  await page.waitForTimeout(300);
  read += (await commands()).length;
});

test("Mock Mode: giữ ảnh và thời lượng đã quét, không quét được", async () => {
  await pick(file("quang-cao.rmmock"));
  await button("Tùy chọn bảng vMix").click();
  await button("Lưu trạng thái làm mock…").click();
  await see("Đã lưu quang-cao.rmmock");
  await invoke("load_mock", { path: file("quang-cao.rmmock") });
  await page.locator(".chip", { hasText: "MOCK MODE" }).waitFor();
  await until(times, ["01:30", "00:30", "00:15", "00:45", "00:20"]);
  // Mục 1 chỉ có ảnh nếu lượt quét bị dừng ở trên đã kịp chụp.
  await until(async () => (await drawn()).length >= 4, true);
  const scan = button("Quét cả danh sách");
  assert.equal(await scan.isDisabled(), true);
  assert.match(await scan.getAttribute("title"), /Mock Mode/);
  assert.equal(await refusal(), "mock");
  await nothingSent();
  await shot("l5-mock");
});

test("có máy chủ ảnh thì đọc luôn được, kể cả khi đang phát, không gửi lệnh nào", async () => {
  await h.killApp();
  await h.stopSim();
  read = 0;
  writeFileSync(file("settings.toml"), `theme = "light"\n[thumbs]\nport = ${THUMBS}\n`);
  await h.startSim("--push-port", PUSH, "--thumb-port", THUMBS);
  await h.startApp();
  page = h.page;
  await invoke("create_plan", { name: "Đang phát", date: "2026-12-28" });
  const cue = { id: "", name: "Chờ", length: 60, after: "continue", items: [] };
  await invoke("edit_plan", { edit: { type: "insertCue", at: 0, cue } });
  await connect();
  await invoke("play", { from: null });
  await input(8).locator(".list-toggle").click();
  await until(times, ["01:30", "00:30", "00:15", "00:45", "00:20"]);
  await until(async () => new Set(await drawn()).size, 5);
  await shot("l6-may-chu-anh-sang");
  assert.match(await h.requests(), new RegExp(`GET /key/${LIST}/items.json`));
  assert.doesNotMatch(await h.requests(), /function|regen/i);

  // Nội dung không được tràn ở bảng hẹp nhất và rộng nhất.
  for (const width of [320, 900]) {
    await page.evaluate((width) => localStorage.setItem("vmix-panel-width", width), String(width));
    await page.reload();
    await input(8).locator(".list-toggle").click();
    await items().first().waitFor();
    const spills = await items().evaluateAll((rows) =>
      rows.filter((row) => {
        const box = row.getBoundingClientRect();
        return [...row.children].some((c) => c.getBoundingClientRect().right > box.right + 1) || box.right > row.closest(".list").getBoundingClientRect().right;
      }).length,
    );
    assert.equal(spills, 0, `bảng rộng ${width}`);
    await shot(`l7-bang-${width}`);
  }
});
