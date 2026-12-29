// Nút lệnh bấm được, chạy thử, fade âm lượng và phím tắt vMix trên EXE thật, chỉ với vMix giả lập.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";

const HTTP = 18688;
const h = harness({ http: HTTP, cdp: 19933 });
const { see, shot } = h;
const KEY = "5e1f0000-0000-4000-8000-0000000000";
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const menu = () => page.locator(".context-menu:popover-open");
const row = (position) => page.locator("li .cue").nth(position - 1);
const chip = (position, index) => row(position).locator("[data-item]").nth(index);
const press = (key) => page.keyboard.press(key);
const toasts = () => page.locator(".toast").count();
const closeToast = () => button("Đóng", page.locator(".toast")).first().click();
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const items = async (position) => (await invoke("plan")).plan.cues[position - 1].items;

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
/** Chờ đủ lâu để chắc là không có lệnh nào tới. */
const nothingSent = async () => {
  await page.waitForTimeout(400);
  assert.deepEqual(await commands(), []);
};

const command = (name, number, title, params = {}) => ({
  id: "",
  label: "",
  type: "vmix",
  function: name,
  input: { key: `${KEY}${number.toString(16).padStart(2, "0")}`, number, title, kind: "Capture" },
  params,
  holdMs: null,
  asText: false,
  noFade: false,
});
const cue = (name, items) => ({ id: "", name, length: 30, after: "continue", items });

async function connect() {
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
}

before(async () => {
  await h.startSim("--push-port", 18689);
  await h.startApp();
  page = h.page;
  await invoke("create_plan", { name: "Tọa đàm", date: "2026-12-28" });
  const cues = [
    cue("Mở màn", [
      command("Cut", 3, "Cam 3"),
      { id: "", label: "Nhắc MC", type: "text" },
      command("CubeZoom", 2, "Cam 2"),
      { ...command("Cut", 1, "Máy đã gỡ"), input: { key: "khong-co", number: 40, title: "Máy đã gỡ", kind: "NDI" } },
      { id: "", label: "Đèn", type: "http", method: "GET", url: `http://127.0.0.1:${HTTP}/den`, contentType: "", body: "" },
    ]),
    cue("Kết", [command("Cut", 2, "Cam 2")]),
  ];
  for (const [at, cue] of cues.entries()) await invoke("edit_plan", { edit: { type: "insertCue", at, cue } });
  await connect();
});
after(h.stopAll);

test("bấm nút là chạy ngay, không đổi cue đang chọn, bấm đúp chỉ chạy một lần", async () => {
  await row(2).locator(".cue-name").click();
  const chosen = () => page.locator("li .cue").evaluateAll((rows) => rows.map((r) => r.getAttribute("aria-current")));
  await until(chosen, ["false", "true"]);
  await chip(1, 0).click();
  await sent("Cut&Input=#03");
  assert.equal(await page.locator(".playback").getAttribute("data-state"), "idle");
  await page.waitForTimeout(350);
  await chip(1, 0).dblclick();
  await sent("Cut&Input=#03");
  await nothingSent();
  assert.equal(await page.locator("dialog[open]").count(), 0, "bấm đúp nút không mở trình sửa");
  assert.deepEqual(await chosen(), ["false", "true"], "cue đang chọn không đổi");
  // Focus không nằm lại trên nút, nên Enter không chạy lệnh lần nữa.
  assert.notEqual(await page.evaluate(() => document.activeElement?.tagName), "BUTTON");
  await chip(1, 1).click();
  await nothingSent();
  await chip(1, 4).click();
  // vMix giả lập trả 404 cho địa chỉ này, nên phải báo lỗi.
  await until(async () => (await h.requests()).includes("GET /den"), true);
  await until(() => chip(1, 4).locator("b").innerText(), "LỖI");
  await until(toasts, 1);
  await closeToast();
});

test("lệnh không chạy được: báo lý do, đánh dấu nút, không báo trùng", async () => {
  await chip(1, 2).click();
  await sent("CubeZoom&Input=#02");
  await see("Chưa chạy được");
  await until(() => chip(1, 2).locator("b").innerText(), "LỖI");
  await page.waitForTimeout(350);
  await chip(1, 2).click();
  await sent("CubeZoom&Input=#02");
  await page.waitForTimeout(200);
  assert.equal(await toasts(), 1);
  await shot("c1-nut-loi");
  await closeToast();
  await chip(1, 3).click();
  await see("vMix đang nối không có input này.");
  await nothingSent();
  await closeToast();
});

test("chuột phải: chạy, nhân bản, xóa, sửa", async () => {
  await chip(1, 0).click({ button: "right" });
  await shot("c2-chuot-phai");
  await button("Chạy ngay", menu()).click();
  await sent("Cut&Input=#03");
  await until(() => menu().count(), 0);

  await chip(1, 0).click({ button: "right" });
  await button("Nhân bản lệnh", menu()).click();
  await until(async () => (await items(1)).length, 6);
  const [first, second] = await items(1);
  assert.notEqual(first.id, second.id);
  assert.deepEqual({ ...first, id: "" }, { ...second, id: "" });

  await chip(1, 1).click({ button: "right" });
  await button("Xóa lệnh", menu()).click();
  assert.equal((await items(1)).length, 6, "phải bấm hai lần mới xóa");
  await button("Bấm lần nữa để xóa", menu()).click();
  await until(async () => (await items(1)).length, 5);

  // Ô văn bản không chạy được nên không có mục Chạy ngay.
  await chip(1, 1).click({ button: "right" });
  assert.equal(await button("Chạy ngay", menu()).count(), 0);
  await press("Escape");
  await until(() => menu().count(), 0);

  await page.locator("li .cue").last().locator("[data-item]").last().click({ button: "right" });
  const box = await menu().boundingBox();
  const view = await page.evaluate(() => [window.innerWidth, window.innerHeight]);
  assert.ok(box.x >= 0 && box.y >= 0 && box.x + box.width <= view[0] && box.y + box.height <= view[1]);
  await button("Sửa lệnh…", menu()).click();
  await dialog().getByText("Sửa lệnh", { exact: true }).waitFor();
  assert.equal(await dialog().getByLabel("Lệnh", { exact: true }).inputValue(), "Cut");
  await nothingSent();
});

test("chạy thử trong trình sửa cue, chưa thêm vào kế hoạch", async () => {
  await button("Chạy thử", dialog()).click();
  await sent("Cut&Input=#02");
  await dialog().getByText("Đã chạy.").waitFor();
  await shot("c3-chay-thu");
  await dialog().getByLabel("Lệnh", { exact: true }).selectOption("CubeZoom");
  assert.equal(await dialog().getByText("Đã chạy.").count(), 0, "kết quả cũ phải biến mất khi đổi lệnh");
  await button("Chạy thử", dialog()).click();
  await sent("CubeZoom&Input=#02&Duration=1000");
  await dialog().getByText("Chưa chạy được.").waitFor();
  assert.equal(await toasts(), 0);
  // Trong hộp thoại, phím tắt vMix không chạy.
  await dialog().getByText("Lệnh trong cue").click();
  await press("c");
  await press("F2");
  await nothingSent();
  await press("Escape");
  await button("Bỏ thay đổi", dialog()).click();
  await until(() => page.locator("dialog[open]").count(), 0);
  assert.equal((await items(2))[0].function, "Cut");
});

test("fade âm lượng: bật cho kế hoạch, tắt riêng từng lệnh", async () => {
  const { info } = (await invoke("plan")).plan;
  assert.deepEqual(info.fade, { on: false, ms: 500, level: 100 });
  await button("Thông tin").click();
  await dialog().getByLabel("Fade âm lượng khi input lên Program").click();
  await dialog().getByLabel("Thời gian fade (ms)").fill("400");
  await dialog().getByLabel("Âm lượng sau khi fade (0–100)").fill("80");
  await shot("c4-fade");
  await button("Lưu", dialog()).click();
  await until(async () => (await invoke("plan")).plan.info.fade, { on: true, ms: 400, level: 80 });

  // Input 2 đang ở Program: tiếng không được hụt về 0.
  await chip(2, 0).click();
  await sent("Cut&Input=#02", "SetVolumeFade&Input=#02&Value=80,400");
  await chip(1, 0).click();
  await sent("SetVolume&Input=#03&Value=0", "Cut&Input=#03", "SetVolumeFade&Input=#03&Value=80,400");
  // Fade xong thì fader đứng ở 80. XML của vMix ghi biên độ, nên đọc qua app.
  await until(async () => (await invoke("connection")).vmix.inputs[2].volume, 80);

  await chip(1, 0).click({ button: "right" });
  await button("Sửa lệnh…", menu()).click();
  await dialog().getByText("Function=SetVolumeFade").waitFor();
  await dialog().getByLabel("Không fade âm lượng ở lệnh này").click();
  assert.equal(await dialog().getByText("Function=SetVolumeFade").count(), 0);
  await button("Cập nhật lệnh", dialog()).click();
  await button("Lưu", dialog()).click();
  await until(async () => (await items(1))[0].noFade, true);
  await chip(1, 0).click();
  await sent("Cut&Input=#03");
});

test("phím tắt vMix", async () => {
  await row(2).locator(".cue-name").click();
  await page.evaluate(() => void (window.still = true));
  // Phím tắt gửi lệnh vMix thuần, không kèm fade.
  const keys = [
    ["1", "PreviewInput&Input=#01"],
    ["0", "PreviewInput&Input=#0a"],
    ["F1", "Cut&Input=#01"],
    ["F5", "Cut&Input=#05"],
    ["F10", "Cut&Input=#0a"],
    ["c", "Cut"],
    ["Control+Enter", "Cut"],
    ["Space", "PlayPause&Input=0"],
    ["Shift+Space", "PlayPause&Input=-1"],
    ["r", "Restart&Input=0"],
    ["n", "NextItem&Input=0"],
    ["b", "PreviousItem&Input=0"],
    ["l", "Loop&Input=0"],
    ["Shift+R", "Restart&Input=-1"],
  ];
  for (const [key, expected] of keys) {
    await press(key);
    await sent(expected);
  }
  assert.equal(await page.evaluate(() => window.still), true, "F5 không được tải lại app");
  // Giữ phím thì chỉ gửi một lần.
  await page.keyboard.down("c");
  for (let i = 0; i < 4; i++) await page.keyboard.down("c");
  await page.keyboard.up("c");
  await sent("Cut");
  // Vừa Cut từ Preview xong thì app chưa biết input nào đang lên sóng, nên chờ tally về đã.
  await page.waitForTimeout(2100);
  // Focus bằng Tab rồi giữ Enter trên nút lệnh cũng chỉ chạy một lần.
  await chip(2, 0).focus();
  await page.keyboard.down("Enter");
  await page.waitForTimeout(400);
  await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  await sent("SetVolume&Input=#02&Value=0", "Cut&Input=#02", "SetVolumeFade&Input=#02&Value=80,400");
  await nothingSent();
  assert.equal(await toasts(), 0);
});

test("phím tắt vMix nhường ô nhập và menu, tắt được, nhớ sau khi mở lại", async () => {
  const field = page.getByPlaceholder("Tìm input theo tên, số hoặc loại");
  await field.click();
  await page.keyboard.type("c 1");
  await press("F2");
  await press("Control+Shift+Digit1");
  assert.equal(await field.inputValue(), "c 1");
  await nothingSent();
  await field.fill("");
  await row(2).locator(".cue-name").click();

  await button("Tiện ích").click();
  await button("Phím tắt…").click();
  await see("Đưa input 1–10 lên Preview");
  await shot("c5-phim-tat");
  await press("c");
  await nothingSent();
  await page.getByLabel("Bật phím tắt vMix").click();
  await until(async () => (await invoke("settings")).vmixKeys, false);
  await press("Escape");
  await press("c");
  await press("1");
  await press("F5");
  await nothingSent();
  assert.equal(await page.evaluate(() => window.still), true);

  await invoke("save_plan", { path: `${h.folder}\\toa-dam.rmplan` });
  await h.killApp();
  await h.startApp();
  page = h.page;
  await button("Tiện ích").click();
  await button("Phím tắt…").click();
  assert.equal(await page.getByLabel("Bật phím tắt vMix").isChecked(), false);
  await page.getByLabel("Bật phím tắt vMix").click();
  await press("Escape");
  await button("Chuyển sang giao diện sáng").click();
  await invoke("open_plan", { path: `${h.folder}\\toa-dam.rmplan` });
  const { plan } = await invoke("plan");
  assert.deepEqual(plan.info.fade, { on: true, ms: 400, level: 80 });
  assert.equal(plan.cues[0].items[0].noFade, true);
  if (!(await page.locator('.chip[data-phase="connected"]').count())) await connect();
  await chip(1, 0).click({ button: "right" });
  await shot("c6-nen-sang");
  await press("Escape");
});

test("mất kết nối: phím tắt im lặng, bấm nút thì báo lý do", async () => {
  // Báo mất kết nối dài hơn địa chỉ máy. Thanh trên không được cao thêm và đẩy nút GO đi.
  const places = async () => {
    const all = [];
    for (const width of [560, 900, 1024, 1160, 1280, 1500]) {
      await page.setViewportSize({ width, height: 800 });
      all.push([width, await page.locator(".go").boundingBox()]);
    }
    return all;
  };
  const still = await places();
  await h.stopSim();
  await page.locator('.chip[data-phase="retrying"]').waitFor({ timeout: 15000 });
  assert.deepEqual(await places(), still);
  await press("c");
  await page.waitForTimeout(200);
  assert.equal(await toasts(), 0);
  await chip(2, 0).click();
  await see("Chưa chạy được");
  await shot("c7-mat-ket-noi");
});
