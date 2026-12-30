// Overlay hai cấp, danh mục vMix và giữ máy không ngủ trên EXE thật, chỉ với vMix giả lập.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";
import { closeWindow as closeWindowOf } from "./win.mjs";

const HTTP = 18588;
const h = harness({ http: HTTP, cdp: 19833 });
const { see, shot } = h;
const KEY = "5e1f0000-0000-4000-8000-0000000000";
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const panel = () => page.locator(".overlay-panel:popover-open");
const ovl = () => page.locator(".vmix-tools > button").nth(1);
const row = (channel) => panel().locator("li").nth(channel - 1);
const state = () => page.locator(".playback").getAttribute("data-state");
const press = (key) => page.keyboard.press(key);
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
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
const closeToast = () => button("Đóng", page.locator(".toast")).first().click();

/** Mở ô chọn input, gõ chữ cần tìm rồi Enter. */
const choose = async (scope, label, text) => {
  await button(label, scope).focus();
  await page.keyboard.type(text);
  await page.locator(".input-combo-list:popover-open [aria-selected=true]").waitFor();
  await press("Enter");
  await page.locator(".input-combo-list:popover-open").waitFor({ state: "detached" });
};

const command = (name, number, title) => ({
  id: "",
  label: "",
  type: "vmix",
  function: name,
  input: { key: `${KEY}${number.toString(16).padStart(2, "0")}`, number, title, kind: "Capture" },
  params: {},
  holdMs: null,
  asText: false,
});
const cue = (name, length, after, items) => ({ id: "", name, length, after, items });

/** Windows đang được yêu cầu giữ thức hay không: 1 là hệ thống, 2 là màn hình. */
const executionState = () => {
  const script = `
    Add-Type -Namespace Rmd -Name Power -MemberDefinition '[DllImport("powrprof.dll")] public static extern uint CallNtPowerInformation(int level, System.IntPtr input, uint inputSize, out uint output, uint outputSize);'
    $state = [uint32]0
    [void][Rmd.Power]::CallNtPowerInformation(16, [IntPtr]::Zero, 0, [ref]$state, 4)
    $state`;
  const text = execFileSync("powershell", ["-NoProfile", "-NonInteractive", "-Command", script], { encoding: "utf8" });
  return Number(text.trim());
};

/** Gửi đúng tin nhắn đóng cửa sổ của Windows, như khi bấm nút X. */
const closeWindow = () => closeWindowOf(h.app.pid);

before(async () => {
  await h.startSim("--push-port", 18589);
  await h.startApp();
  page = h.page;
  await invoke("create_plan", { name: "Tọa đàm", date: "2026-12-28" });
  const cues = [
    cue("Mở màn", 30, "continue", [command("Cut", 1, "Cam 1")]),
    cue("Phỏng vấn", 1, "waitGo", [command("Cut", 3, "Cam 3")]),
    cue("Kết", 30, "continue", [command("Cut", 2, "Cam 2")]),
  ];
  for (const [at, cue] of cues.entries()) await invoke("edit_plan", { edit: { type: "insertCue", at, cue } });
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
});
after(h.stopAll);

test("gán input và bật tắt tay từng kênh", async () => {
  // Show mẫu đang bật logo ở kênh 1.
  await until(() => ovl().innerText(), "OVL\n1");
  await press("Control+Shift+Digit2");
  await see("Kênh này chưa gán input");
  await closeToast();
  await ovl().click();
  assert.equal(await row(1).locator(".channel").getAttribute("title"), "Đang hiện: Logo chương trình.png");
  await choose(page, "Input của kênh 1", "11");
  await choose(page, "Input của kênh 2", "15");
  await button("Tắt ngay kênh 1", panel()).click();
  await sent("OverlayInput1Out");
  await button("Bật ngay kênh 2", panel()).click();
  await sent("OverlayInput2In&Input=#0f");
  await until(() => ovl().innerText(), "OVL\n2");
  await shot("o1-bang-overlay");
  await press("Escape");
  await press("Control+Shift+Digit2");
  await sent("OverlayInput2Out");
  await until(() => ovl().innerText(), "OVL");
});

test("chọn overlay trong trình sửa cue, báo trước khi không hiện được", async () => {
  await ovl().click();
  await page.getByLabel("Bật kênh 1 khi phát").click();
  await until(() => page.getByLabel("Chế độ của kênh 1").inputValue(), "always");
  await press("Escape");
  await page.locator("li .cue").nth(1).locator(".cue-time").dblclick();
  await button("Thêm overlay", dialog()).click();
  await dialog().getByText("Input của kênh: Logo chương trình.png").waitFor({ state: "attached" });
  await choose(dialog(), "Input của kênh 1", "14");
  await dialog().getByText("đang để Luôn bật, nên overlay này không hiện").waitFor();
  await button("Thêm overlay", dialog()).click();
  await dialog().getByLabel("Kênh overlay").nth(1).selectOption("3");
  await dialog().getByText("Kênh 3 chưa gán input").waitFor();
  await choose(dialog(), "Input của kênh 3", "15");
  await shot("o2-sua-cue");
  await button("Lưu", dialog()).click();
  const chip = page.locator("li .item-overlay").first();
  await until(() => chip.innerText(), "Overlay 1: Bảng tên · Khách mời\nKHÔNG HIỆN");
  await ovl().click();
  await page.getByLabel("Chế độ của kênh 1").selectOption("yieldToCue");
  await press("Escape");
  await until(() => chip.innerText(), "Overlay 1: Bảng tên · Khách mời");
});

test("phát: cue mượn kênh của logo rồi trả lại, nhảy cue không nháy logo", async () => {
  await page.locator("li .cue").first().locator(".cue-name").click();
  await press("p");
  await until(state, "running");
  await sent("OverlayInput1In&Input=#0b", "Cut&Input=#01");
  await button("Thao tác với cue 2").click();
  await button("Phát từ cue này").click();
  await sent("OverlayInput1In&Input=#0e", "OverlayInput3In&Input=#0f", "Cut&Input=#03");
  await until(state, "holding");
  await until(() => ovl().innerText(), "OVL\n1 3");
  await shot("o3-cho-go");
  await press("g");
  await sent("OverlayInput1In&Input=#0b", "OverlayInput3Out", "Cut&Input=#02");
  await button("Thao tác với cue 1").click();
  await button("Phát từ cue này").click();
  await sent("Cut&Input=#01");
  await ovl().click();
  await see("Đang phát, thay đổi ở đây có hiệu lực ngay");
  await page.getByLabel("Bật kênh 1 khi phát").click();
  await sent("OverlayInput1Out");
  await page.getByLabel("Bật kênh 1 khi phát").click();
  await sent("OverlayInput1In&Input=#0b");
  await shot("o4-dang-phat");
  await press("Escape");
  await button("Dừng").click();
  await sent("OverlayInput1Out");
  await until(state, "idle");
});

test("tắt tự chuyển thì chỉ còn bật tay", async () => {
  await ovl().click();
  await page.getByLabel("Tự chuyển overlay").click();
  await see("Đang tắt tự chuyển");
  await press("Escape");
  await until(() => ovl().innerText(), "OVL\nbằng tay");
  await press("p");
  await sent("Cut&Input=#01");
  await button("Dừng").click();
  await press("Control+z");
  await until(() => ovl().innerText(), "OVL");
});

test("mất vMix giữa chừng: báo ở nút OVL, nối lại thì cue kế bật lại logo", async () => {
  await press("p");
  await sent("OverlayInput1In&Input=#0b", "Cut&Input=#01");
  await h.stopSim();
  const height = () => page.locator(".playback").evaluate((bar) => bar.offsetHeight);
  const before = await height();
  await page.locator('.chip[data-phase="retrying"]').waitFor();
  await page.locator(".not-sending").waitFor();
  assert.equal(await height(), before, "thanh phát không được đổi chiều cao, timeline sẽ bị xô");
  await ovl().click();
  await choose(page, "Input của kênh 1", "15");
  await row(1).getByText("Chưa gửi được, vì mất kết nối.").waitFor();
  await shot("o5-loi-overlay");
  await press("Escape");
  await page.locator(".vmix-tools > button .warn").waitFor();
  await h.startSim("--push-port", 18589);
  read = 0;
  await page.locator('.chip[data-phase="connected"]').waitFor({ timeout: 15000 });
  await button("Thao tác với cue 3").click();
  await button("Phát từ cue này").click();
  await sent("OverlayInput1In&Input=#0f", "Cut&Input=#02");
  await until(() => page.locator(".vmix-tools > button .warn").count(), 0);
  await button("Dừng").click();
  await sent("OverlayInput1Out");
  await press("Control+z");
  await page.locator("li .cue").first().locator(".cue-name").click();
});

test("ô chọn input: gõ không dấu, đúng số thì chọn sẵn, mũi tên, Esc chỉ đóng danh sách", async () => {
  await ovl().click();
  const box = button("Input của kênh 4", panel());
  const list = () => page.locator(".input-combo-list:popover-open");
  const chosen = () => list().locator("[aria-selected=true]").getAttribute("title");
  await box.focus();
  await page.keyboard.type("bang");
  await until(() => list().locator("[role=option]").count(), 2);
  await until(chosen, "Bảng tên · Khách mời");
  await press("ArrowDown");
  await until(chosen, "Bảng tỷ số");
  const name = await list().locator("[aria-selected=true] > span:last-child").evaluate((el) => [el.scrollWidth, el.clientWidth]);
  assert.ok(name[0] <= name[1], "tên input bị cắt");
  await page.waitForTimeout(300);
  await shot("o11-tim-input");
  await press("Escape");
  assert.equal(await list().count(), 0);
  assert.equal(await panel().count(), 1, "bảng OVL vẫn mở");
  assert.equal(await box.innerText(), "Chưa gán input");
  // P, G, W là phím phát. Gõ chúng để tìm input thì show không được chạy.
  for (const key of ["g", "p", "w"]) {
    await page.keyboard.type(key.repeat(3));
    await until(() => list().getByRole("combobox").inputValue(), key.repeat(3));
    await press("Escape");
  }
  assert.equal(await state(), "idle");
  assert.deepEqual(await commands(), []);
  // Cam 1 cũng có số 1 trong tên, nhưng gõ số thì ưu tiên số input.
  await page.keyboard.type("3");
  await until(chosen, "Cam 3 · Khách mời");
  await list().getByRole("combobox").fill("khong co input nay");
  await list().getByText("Không").first().waitFor();
  await press("Enter");
  assert.equal(await list().count(), 1, "không có kết quả thì Enter không làm gì");
  await list().getByRole("combobox").fill("");
  await press("Escape");
  // Bỏ gán.
  await choose(panel(), "Input của kênh 4", "3");
  await until(() => box.innerText(), "3. Cam 3 · Khách mời");
  await box.click();
  await list().getByText("Chưa gán input").click();
  await until(() => box.innerText(), "Chưa gán input");
  await press("Escape");
});

test("overlay thêm: mười dòng chung kênh, bật dòng này thay dòng kia, không tự bật khi phát", async () => {
  await ovl().click();
  const extras = () => panel().locator(".extras > ul > li");
  for (let number = 1; number <= 10; number++) {
    if (number === 1) await choose(panel(), "Thêm overlay", "1");
    else {
      // Con trỏ còn ở nút Thêm overlay, nên gõ tiếp là thêm tiếp.
      await page.keyboard.type(String(number));
      await page.locator(".input-combo-list:popover-open [aria-selected=true]").waitFor();
      await press("Enter");
    }
    await until(() => extras().count(), number);
  }
  const saved = async () => (await invoke("plan")).plan.overlays.extras;
  assert.deepEqual((await saved()).map((o) => o.input.number), [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
  const [{ channel }] = await saved();
  assert.deepEqual(new Set((await saved()).map((o) => o.channel)), new Set([channel]));
  assert.ok(!(await invoke("plan")).plan.overlays.channels.some((o) => o.channel === channel), "kênh gợi ý phải trống");
  await shot("o12-overlay-them");

  const manual = (index) => extras().nth(index).locator(".manual");
  await manual(0).click();
  await sent(`OverlayInput${channel}In&Input=#01`);
  await until(() => manual(0).innerText(), "Tắt");
  await manual(1).click();
  await sent(`OverlayInput${channel}In&Input=#02`);
  await until(() => manual(1).innerText(), "Tắt");
  assert.equal(await manual(0).innerText(), "Bật");
  await manual(1).click();
  await sent(`OverlayInput${channel}Out`);
  await until(() => manual(1).innerText(), "Bật");

  // Chung kênh với dòng chính đang gán logo: hai dòng thay nhau, và báo trước.
  await extras().nth(2).getByRole("combobox").selectOption("1");
  await extras().nth(2).getByText("Bật dòng này sẽ thay nó").waitFor();
  await manual(2).click();
  await sent("OverlayInput1In&Input=#03");
  await button("Bật ngay kênh 1", panel()).click();
  await sent("OverlayInput1In&Input=#0b");
  await until(() => manual(2).innerText(), "Bật");
  await button("Tắt ngay kênh 1", panel()).click();
  await sent("OverlayInput1Out");

  const before = await extras().count();
  await extras().nth(2).getByRole("button", { name: /^Bỏ/ }).click();
  await until(() => extras().count(), before - 1);
  await press("Escape");
  await page.locator("li .cue").first().locator(".cue-time").click();
  await press("p");
  await sent("OverlayInput1In&Input=#0b", "Cut&Input=#01");
  await button("Dừng").click();
  await sent("OverlayInput1Out");
});

test("danh mục vMix: màu có sẵn, Custom hiện khi có nhãn", async () => {
  await button("Danh mục vMix").click();
  const menu = () => page.locator(".menu:popover-open");
  await until(() => menu().locator("button").allInnerTexts(), [
    "Tất cả", "Đỏ", "Xanh lá", "Cam", "Tím", "Xanh ngọc", "Xanh dương", "Sửa nhãn…",
  ]);
  await button("Sửa nhãn…", menu()).click();
  await dialog().getByLabel("Custom 3", { exact: true }).fill("Khách mời");
  await dialog().getByLabel("Đỏ", { exact: true }).fill("Camera");
  await shot("o6-nhan-danh-muc");
  await button("Lưu", dialog()).click();
  await button("Danh mục vMix").click();
  await shot("o7-danh-muc");
  assert.ok((await menu().boundingBox()).width < 360, "menu quá rộng");
  await button("Khách mời", menu()).click();
  await sent("SelectCategory&Value=Custom3");
  await button("Danh mục vMix").click();
  await button("Camera", menu()).click();
  await sent("SelectCategory&Value=Red");
});

test("lưu rồi mở lại còn đủ overlay và nhãn", async () => {
  const path = `${h.folder}\\toa-dam.rmplan`;
  await invoke("save_plan", { path });
  const saved = (await invoke("plan")).plan;
  await invoke("close_plan");
  await invoke("open_plan", { path });
  const { plan } = await invoke("plan");
  assert.deepEqual(plan, saved);
  assert.equal(plan.categoryLabels.Custom3, "Khách mời");
  assert.equal(plan.overlays.channels.length, 2);
  assert.equal(plan.cues[1].overlays.length, 2);
});

test("giữ máy không ngủ, và không cho thoát ngay", async () => {
  const toggle = async () => {
    await button("Tiện ích").click();
    await button("Giữ máy không ngủ").click();
  };
  const shown = page.locator(".statusbar").getByText("Đang giữ máy không ngủ");
  const before = executionState();
  await toggle();
  await shown.waitFor();
  assert.equal(executionState() & 3, 3, "Windows chưa nhận yêu cầu");
  await shot("o8-giu-may-thuc");
  await button("Tiện ích").click();
  assert.equal(await button("Giữ máy không ngủ").getAttribute("aria-pressed"), "true");
  await button("Giữ máy không ngủ").click();
  await shown.waitFor({ state: "detached" });
  // Số này của cả máy, nên chương trình khác có thể làm nó nhấp nháy. Chờ nó về mức cũ.
  await until(executionState, before);

  await toggle();
  await shown.waitFor();
  await closeWindow();
  await dialog().getByText("Đang giữ máy không ngủ").waitFor();
  await shot("o9-hoi-khi-thoat");
  await button("Ở lại", dialog()).click();
  await button("Chuyển sang giao diện sáng").click();
  await ovl().click();
  await shot("o10-nen-sang");
  await press("Escape");
  assert.equal(h.app.exitCode, null);
});

test("dừng và thoát thì overlay tắt hết trước khi app đóng", async () => {
  await press("p");
  await sent("OverlayInput1In&Input=#0b", "Cut&Input=#01");
  // Đang phát thì nút X chỉ ẩn cửa sổ, muốn thoát phải chọn Thoát app.
  await button("Kế hoạch").click();
  await button("Thoát app").click();
  await button("Dừng và thoát", dialog()).click();
  const exited = new Promise((ok) => h.app.once("exit", ok));
  await button("Tắt chế độ này và thoát", dialog()).click().catch((error) => assert.match(String(error), /has been closed/));
  await exited;
  await sent("OverlayInput1Out");
});
