// Bus âm thanh, đặt video về đầu, nút trên input và khung tally trên EXE thật, chỉ với vMix giả lập.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";

const HTTP = 18788;
const PUSH = 18789;
const h = harness({ http: HTTP, cdp: 20033, push: PUSH });
const { see, shot } = h;
const KEY = "5e1f0000-0000-4000-8000-0000000000";
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const chip = (position, index) => page.locator("li .cue").nth(position - 1).locator("[data-item]").nth(index);
const input = (number) => page.locator("li.row").filter({ has: page.locator(`.number:text-is("${number}")`) });
const control = (number, name) => input(number).locator(`[data-control="${name}"]`);
const closeToast = () => button("Đóng", page.locator(".toast")).first().click();
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const plan = async () => (await invoke("plan")).plan;

/** Lệnh vMix giả lập nhận thêm từ lần gọi trước. */
let read = 0;
const commands = async () => {
  const text = await (await fetch(`http://127.0.0.1:${HTTP}/_commands`)).text();
  const lines = text.split("\n").filter((line) => line && !line.includes("SnapshotInput"));
  return lines.map((line) => line.replace(/^\d+ Function=/, "").replaceAll(KEY, "#")).slice(read);
};
const sent = async (...expected) => {
  await until(commands, expected);
  read += expected.length;
};
const nothingSent = async () => {
  await page.waitForTimeout(400);
  assert.deepEqual(await commands(), []);
};
/** Một thuộc tính của input trong XML của vMix giả lập. */
const attribute = async (number, name) => {
  const xml = await (await fetch(`http://127.0.0.1:${HTTP}/api/`)).text();
  return new RegExp(`number="${number}"[^>]* ${name}="([^"]*)"`).exec(xml)[1];
};

const command = (name, number, title) => ({
  id: "",
  label: "",
  type: "vmix",
  function: name,
  input: { key: `${KEY}${number.toString(16).padStart(2, "0")}`, number, title, kind: "Capture" },
  params: {},
  holdMs: 0,
  asText: false,
});
const cue = (name, items) => ({ id: "", name, length: 30, after: "continue", items });
const connected = () => page.locator('.chip[data-phase="connected"]').waitFor();

before(async () => {
  await h.startSim("--push-port", PUSH);
  await h.startApp();
  page = h.page;
  await invoke("create_plan", { name: "Điều khiển", date: "2026-12-28" });
  const cues = [
    cue("Mở màn", [command("Cut", 3, "Cam 3"), command("Cut", 2, "Cam 2"), command("PreviewInput", 3, "Cam 3")]),
    cue("Phóng sự", [command("Cut", 7, "Phóng sự")]),
  ];
  for (const [at, cue] of cues.entries()) await invoke("edit_plan", { edit: { type: "insertCue", at, cue } });
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await connected();
  await until(async () => (await invoke("connection")).liveTally, true);
});
after(h.stopAll);

test("khung tally trên nút lệnh theo kịp vMix, không đổi cỡ nút, không vẽ lại timeline", async () => {
  const tallies = () =>
    page.locator(".timeline [data-item]").evaluateAll((items) => items.map((i) => i.querySelector(".item-tally")?.dataset.tally ?? "off"));
  await h.call("Function=PreviewInput&Input=1");
  await h.call("Function=CutDirect&Input=1");
  await until(tallies, ["off", "off", "off", "off"]);
  const size = async () => JSON.stringify(await chip(1, 0).boundingBox());
  const before = await size();
  await page.evaluate(() => {
    window.changes = [];
    window.watch = new MutationObserver((list) => {
      for (const { target, addedNodes, removedNodes } of list) {
        const names = [...addedNodes, ...removedNodes].map((node) => node.className);
        window.changes.push({ at: Date.now(), item: Boolean(target.dataset?.item), names });
      }
    });
    window.watch.observe(document.querySelector(".timeline"), { subtree: true, childList: true, attributes: true, characterData: true });
  });
  const start = Date.now();
  await h.call("Function=CutDirect&Input=3");
  await until(tallies, ["program", "off", "program", "off"]);
  const changes = await page.evaluate(() => (window.watch.disconnect(), window.changes));
  assert.deepEqual(changes.map(({ item, names }) => [item, names]), [[true, ["item-tally"]], [true, ["item-tally"]]]);
  const took = changes[0].at - start;
  assert.ok(took < 200, `khung tally hiện sau ${took} ms`);
  assert.equal(await size(), before, "nút không được đổi cỡ hay vị trí");

  await h.call("Function=PreviewInput&Input=2");
  await until(tallies, ["program", "preview", "program", "off"]);
  await chip(1, 1).getByRole("img", { name: "Đang ở Preview" }).waitFor();
  await chip(1, 0).getByRole("img", { name: "Đang lên Program" }).waitFor();
  await shot("d1-tally-toi");
  read = (await commands()).length + read;
});

test("nút trên input: Preview, Cut, phát, phát lại từ đầu, tạm dừng", async () => {
  await control(4, "PreviewInput").click();
  await sent("PreviewInput&Input=#04");
  await page.locator('li.row[data-tally="preview"]', { hasText: "Máy trình chiếu" }).waitFor();
  // Bấm đúp cũng chỉ cắt một lần.
  await control(2, "Cut").dblclick();
  await sent("Cut&Input=#02");
  await nothingSent();
  await page.locator('li.row[data-tally="program"]', { hasText: "Cam 2" }).waitFor();
  assert.equal(await page.evaluate(() => document.activeElement?.closest(".controls")), null, "nút không giữ focus");

  // Có ảnh thu nhỏ thì bảng hẹp chỉ hiện icon trạng thái, tên nằm ở dòng gợi ý.
  const state = () =>
    input(7).locator(".state").evaluate((state) => [state.title, state.querySelector(".left")?.innerText].filter(Boolean).join(" "));
  assert.equal(await state(), "Tạm dừng");
  await control(7, "Play").click();
  await sent("Play&Input=#07");
  await until(state, "Đang chạy còn 03:02");
  await control(7, "Restart").click();
  await sent("Restart&Input=#07");
  await until(state, "Đang chạy còn 03:04");
  await until(state, "Đang chạy còn 03:02");
  await shot("d2-nut-input-toi");
  await control(7, "Pause").click();
  await sent("Pause&Input=#07");
  await control(7, "Play").waitFor();
  const paused = await state();
  assert.match(paused, /^Tạm dừng còn 03:0[12]$/);
  await page.waitForTimeout(1300);
  assert.equal(await state(), paused, "đang dừng thì không đếm");
  assert.equal(await page.locator(".toast").count(), 0);
});

test("clip chạy hết: hiện Đã hết, clip lặp thì đếm lại", async () => {
  await h.call("Function=LoopOn&Input=6");
  await h.call("Function=Play&Input=6");
  read += 2;
  const left = () => input(6).locator(".left").innerText();
  await until(left, "còn 00:11");
  await h.call("Function=LoopOff&Input=6");
  read += 1;
  await input(6).locator('.state[data-state="completed"]').waitFor({ timeout: 15000 });
  assert.equal(await input(6).locator(".left").count(), 0);
  await see("Đã hết");
});

test("đặt mọi video về đầu bằng tay, có video đang lên sóng thì hỏi lại", async () => {
  assert.notEqual(await attribute(7, "position"), "0");
  await button("Đặt mọi video về đầu").click();
  await see("Đã đặt 4 video về đầu");
  const restarts = async () => (await commands()).toSorted();
  const all = [6, 7, 8, 9].map((n) => `Restart&Input=#0${n}`);
  await until(restarts, all);
  read += 4;
  for (const n of [6, 7]) assert.equal(await attribute(n, "position"), "0");
  await closeToast();

  await h.call("Function=Play&Input=7");
  await h.call("Function=CutDirect&Input=7");
  read += 2;
  await page.locator('li.row[data-tally="program"]', { hasText: "Phóng sự" }).waitFor();
  // Bấm đúp chưa phải là đã xác nhận.
  await button("Đặt mọi video về đầu").dblclick();
  await nothingSent();
  await shot("d3-hoi-lai");
  await button("Có video đang lên sóng, bấm lần nữa").click();
  await until(restarts, all);
  read += 4;
  await closeToast();
});

test("chọn bus và đặt video về đầu khi bắt đầu phát", async () => {
  await button("Thông tin").click();
  const buses = dialog().getByRole("group", { name: "Bật thêm bus khi input lên Program" });
  await buses.getByLabel("C", { exact: true }).click();
  await buses.getByLabel("A", { exact: true }).click();
  await dialog().getByLabel("Đặt mọi video về đầu trước khi phát chương trình").click();
  await buses.scrollIntoViewIfNeeded();
  await shot("d4-thong-tin");
  await button("Lưu", dialog()).click();
  await until(async () => (await plan()).info.buses, ["A", "C"]);
  assert.equal((await plan()).info.rewind, true);

  await chip(1, 1).click();
  await sent("Cut&Input=#02", "AudioBusOn&Input=#02&Value=A", "AudioBusOn&Input=#02&Value=C");
  assert.equal(await attribute(2, "audiobusses"), "A,C,M");
  // Nút trên input và phím tắt gửi đúng một lệnh, không kèm bus.
  await control(1, "Cut").click();
  await sent("Cut&Input=#01");

  // Tắt bus riêng ở một lệnh, xem trước đổi theo.
  await chip(1, 1).click({ button: "right" });
  await button("Sửa lệnh…").click();
  await dialog().getByText("Function=AudioBusOn").waitFor();
  await shot("d5-trinh-tao-lenh");
  await dialog().getByLabel("Không định tuyến bus ở lệnh này").click();
  assert.equal(await dialog().getByText("Function=AudioBusOn").count(), 0);
  await button("Cập nhật lệnh", dialog()).click();
  await button("Lưu", dialog()).click();
  await until(async () => (await plan()).cues[0].items[1].noBus, true);

  // Phát từ cue 2: mọi video về đầu trước, rồi mới tới lệnh của cue.
  await page.waitForTimeout(350);
  await page.locator("li .cue").nth(1).locator(".cue-name").click();
  await page.evaluate(() => document.activeElement?.blur());
  await page.keyboard.press("p");
  const got = async () => (await commands()).length;
  await until(got, 7);
  const list = await commands();
  assert.deepEqual(list.slice(0, 4).toSorted(), [6, 7, 8, 9].map((n) => `Restart&Input=#0${n}`));
  assert.deepEqual(list.slice(4), ["Cut&Input=#07", "AudioBusOn&Input=#07&Value=A", "AudioBusOn&Input=#07&Value=C"]);
  read += 7;
  await invoke("stop");
  await nothingSent();
});

test("bảng rộng, ảnh to, nền sáng và lưu lại kế hoạch", async () => {
  await shot("d6-toi");
  await button("Chuyển sang giao diện sáng").click();
  await page.waitForTimeout(200);
  await shot("d7-sang");
  const path = `${h.folder}\\dieu-khien.rmplan`;
  await invoke("save_plan", { path });
  await invoke("open_plan", { path });
  const { info, cues } = await plan();
  assert.deepEqual([info.buses, info.rewind, cues[0].items[1].noBus, cues[0].items[0].noBus], [["A", "C"], true, true, false]);
  // Dòng không được tràn chữ ở mọi bề rộng của bảng.
  await page.setViewportSize({ width: 1920, height: 1000 });
  for (const width of [320, 420, 700, 900]) {
    await page.evaluate((width) => localStorage.setItem("vmix-panel-width", width), String(width));
    await page.reload();
    await input(22).waitFor();
    const spills = await page.locator("li.row").evaluateAll((rows) =>
      rows.filter((row) => {
        const box = row.getBoundingClientRect();
        const parts = [...row.children].map((child) => child.getBoundingClientRect()).filter((part) => part.width > 0);
        const outside = parts.some((p) => p.right > box.right + 1 || p.bottom > box.bottom + 1 || p.top < box.top - 1);
        const overlap = parts.some((a, i) =>
          parts.slice(i + 1).some((b) => a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1),
        );
        return outside || overlap;
      }).length,
    );
    assert.equal(spills, 0, `bảng rộng ${width}`);
    // Danh sách nằm dưới ô hình 16:9 có chiều cao lẻ, nên số đo có thể lệch vài phần triệu px.
    assert.equal(Math.round((await input(1).boundingBox()).height * 100) / 100, width === 900 ? 36 : 60);
    await shot(`d8-bang-${width}`);
  }
});

test("mất kết nối: bỏ khung tally, khóa các nút trên input", async () => {
  await h.stopSim();
  await page.locator('.chip[data-phase="retrying"]').waitFor({ timeout: 15000 });
  await until(() => page.locator(".item-tally").count(), 0);
  assert.equal(await control(1, "Cut").isDisabled(), true);
  assert.equal(await button("Đặt mọi video về đầu").isDisabled(), true);
  await shot("d9-mat-ket-noi");
});
