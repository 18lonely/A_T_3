// Phát chương trình và tự chụp ảnh trên EXE thật, chỉ với vMix giả lập. Cần build trước: npm run build:debug
import assert from "node:assert/strict";

import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";
import { closeWindow, shown } from "./win.mjs";

const HTTP = 18488;
const h = harness({ http: HTTP, cdp: 19733 });
const { see, shot } = h;
const KEY = "5e1f0000-0000-4000-8000-00000000000";
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const bar = () => page.locator(".playback");
const state = () => bar().getAttribute("data-state");
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const running = () => page.locator("li .cue[data-running] .cue-name").textContent();
const press = (key) => page.keyboard.press(key);
/** Các lệnh vMix giả lập đã nhận theo thứ tự, không kể lệnh chụp ảnh. */
const commands = async () => {
  const text = await (await fetch(`http://127.0.0.1:${HTTP}/_commands`)).text();
  const lines = text.split("\n").filter((line) => line && !line.includes("SnapshotInput"));
  return lines.map((line) => line.replace(/^\d+ Function=/, "").replaceAll(KEY, "#"));
};
/** Quá thời gian chống bấm đúp GO. */
const breathe = () => new Promise((ok) => setTimeout(ok, 350));

const command = (name, number, holdMs = null, title = `Input ${number}`) => ({
  id: "",
  label: "",
  type: "vmix",
  function: name,
  input: { key: `${KEY}${number}`, number, title, kind: "Capture" },
  params: {},
  holdMs,
  asText: false,
});
const cue = (name, length, after, items) => ({ id: "", name, length, after, items });

async function open(cues) {
  await invoke("create_plan", { name: "Đêm nhạc", date: "2026-12-28" });
  for (const [at, cue] of cues.entries()) await invoke("edit_plan", { edit: { type: "insertCue", at, cue } });
  await until(() => page.locator(".timeline li").count(), cues.length);
}
const connect = async () => {
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
};

before(async () => {
  // Cổng không có ai nghe, để app phải tự chụp ảnh.
  writeFileSync(join(h.folder, "settings.toml"), "[thumbs]\nport = 18498\n");
  await h.startSim("--no-push");
  await h.startApp();
  page = h.page;
});
after(h.stopAll);

test("chưa nối vMix thì chưa phát được", async () => {
  await open([cue("Mở màn", 1, "continue", [])]);
  assert.equal(await button(/^Phát/).isDisabled(), true);
  await see("Kết nối vMix hoặc tải mock trước khi phát");
  // Ô địa chỉ đang có con trỏ, gõ vào đó không phải là phím tắt.
  await press("p");
  assert.equal(await page.locator(".toast").count(), 0);
  await page.getByLabel("Địa chỉ máy vMix").blur();
  await press("p");
  await see("Chưa phát được");
  await button("Đóng", page.locator(".toast")).click();
});

test("không có máy chủ ảnh thì tự chụp qua vMix", async () => {
  await connect();
  const drawn = () =>
    page.locator(".inputs img.thumb").evaluateAll((all) => all.filter((i) => i.complete && i.naturalWidth > 0).length);
  for (let i = 0; (await drawn()) < 12; i++) {
    assert.ok(i < 100, `mới có ${await drawn()} ảnh`);
    await new Promise((ok) => setTimeout(ok, 100));
  }
  assert.equal(await page.locator(".thumb-hint").count(), 0);
  assert.match(await h.requests(), /Function=SnapshotInput&Input=5e1f0000/);
  await shot("p1-tu-chup-anh");
});

test("phát theo giờ, giữ ở Chờ GO, GO sang cue kế", async () => {
  await open([
    cue("Hình hiệu", 2, "continue", [command("Cut", 6, 1000, "Hình hiệu mở đầu.mp4"), command("Fade", 1, null, "Cam 1")]),
    cue("Phỏng vấn", 1, "waitGo", [command("Cut", 2, null, "Cam 2")]),
    cue("Khách mời", 60, "continue", [command("Cut", 3, null, "Cam 3")]),
    cue("Kết", 5, "continue", []),
  ]);
  await see("Sẵn sàng phát từ cue 1");
  // GO không được nhích giữa các trạng thái, để tay đang chờ trên nút không bấm trượt.
  const place = () => page.locator(".go").boundingBox();
  const still = await place();
  const progress = page.locator(".cue-progress");
  assert.equal(await progress.count(), 0);
  await shot("p2-san-sang");
  await press("p");
  await until(state, "running");
  await see("Lệnh 1/2");
  assert.deepEqual(await place(), still);
  const filled = () => progress.evaluate((bar) => new DOMMatrix(getComputedStyle(bar).transform).a);
  const early = await filled();
  await new Promise((ok) => setTimeout(ok, 400));
  assert.ok((await filled()) > early && early < 1, "vạch tiến độ không chạy");
  await shot("p3-dang-phat");
  await see("Lệnh 2/2");
  await until(running, "Phỏng vấn");
  await until(state, "holding");
  await bar().getByText("CHỜ GO").waitFor();
  assert.deepEqual(await place(), still);
  assert.equal(await progress.count(), 0, "đang chờ thì không có gì để đếm");
  assert.equal(await page.locator(".go").getAttribute("data-ready"), "true");
  await shot("p4-cho-go");
  assert.deepEqual(await commands(), ["Cut&Input=#6", "Fade&Input=#1", "Cut&Input=#2"]);
  await page.locator(".go").dblclick();
  await until(running, "Khách mời");
  assert.equal(await state(), "running");
  assert.equal(await page.locator(".go").isDisabled(), true);
  await see("Tiếp theo: Kết");
});

test("đang phát thì khóa đổi thứ tự, vẫn sửa được chế độ chờ", async () => {
  await button("Thao tác với cue 4").click();
  await page.locator(".menu:popover-open").getByText("Dừng phát để đổi thứ tự").waitFor();
  for (const name of ["Lên", "Lên đầu", "Chèn cue phía trước", "Nhân bản"]) {
    assert.equal(await button(name).isDisabled(), true, name);
  }
  assert.equal(await button("Xóa cue").count(), 0);
  const menu = await page.locator(".menu:popover-open").boundingBox();
  assert.ok(menu.y >= 0 && menu.y + menu.height <= (await page.evaluate(() => innerHeight)), "menu tràn khỏi cửa sổ");
  await shot("p5-khoa-thu-tu");
  await press("Escape");
  assert.equal(await button("Thêm cue").isDisabled(), true);
  await press("Control+z");
  await see("Đang phát chương trình. Dừng phát trước khi đổi thứ tự");
  await button("Đóng", page.locator(".toast")).click();
  assert.equal(await page.locator(".timeline li").count(), 4);
  await press("w");
  await until(() => page.locator('.after[data-after="waitGo"]').count(), 2);
  await press("w");
  await until(() => page.locator('.after[data-after="waitGo"]').count(), 1);
});

test("tạm dừng giữ nguyên thời gian còn lại", async () => {
  await press("p");
  await until(state, "paused");
  const left = await page.locator(".now-time").textContent();
  await new Promise((ok) => setTimeout(ok, 1300));
  assert.equal(await page.locator(".now-time").textContent(), left);
  await shot("p6-tam-dung");
  await press("p");
  await until(state, "running");
});

test("gõ chữ trong ô không chạy phím phát", async () => {
  await page.locator("li .cue", { hasText: "Khách mời" }).locator(".cue-name").dblclick();
  const notes = dialog().getByLabel("Ghi chú", { exact: true });
  await notes.click();
  await notes.pressSequentially("pgw c PGW");
  assert.equal(await state(), "running");
  assert.equal(await running(), "Khách mời");
  assert.equal(await notes.inputValue(), "pgw c PGW");
  await dialog().getByLabel("Ghi chú", { exact: true }).fill("");
  await button("Hủy", dialog().locator("> footer")).click();
});

test("tải lại giao diện không làm dừng show", async () => {
  const before = (await commands()).length;
  await page.reload();
  await until(running, "Khách mời");
  assert.equal(await state(), "running");
  assert.equal((await commands()).length, before, "không chạy lại lệnh nào");
});

test("đóng cửa sổ khi đang phát thì chạy tiếp, thoát app thì hỏi trước", async () => {
  await closeWindow(h.app.pid);
  await until(() => shown(h.app.pid), { main: false, mini: "Đang phát" });
  assert.equal(h.app.exitCode, null);
  await invoke("open_main");
  await until(() => shown(h.app.pid), { main: true, mini: null });
  assert.equal(await state(), "running");

  await button("Kế hoạch").click();
  await button("Thoát app").click();
  await see("Thoát lúc này thì các cue sau không chạy nữa");
  await shot("p7-hoi-khi-dong");
  await button("Ở lại").click();
  assert.equal(await state(), "running");
});

test("phát từ một cue bất kỳ, dừng, lỗi hiện trên nút lệnh", async () => {
  await button("Dừng").click();
  await until(state, "idle");
  await open([
    cue("Một", 30, "continue", [command("Cut", 1)]),
    cue("Hai", 0, "waitGo", [command("HamLa", 2, null, "Cam 2"), command("Cut", 4, null, "Máy trình chiếu")]),
    cue("Ba", 1, "loopUntilGo", [command("Cut", 5, null, "Phóng viên")]),
  ]);
  await breathe();
  await button("Thao tác với cue 2").click();
  await button("Phát từ cue này").click();
  await until(state, "holding");
  await page.locator('.item[data-problem="rejected"]', { hasText: "LỖI" }).waitFor();
  assert.deepEqual((await commands()).slice(-2), ["HamLa&Input=#2", "Cut&Input=#4"]);
  await shot("p8-lenh-loi");
  await press("g");
  await until(state, "looping");
  await see("Đang lặp, chờ GO");
  await until(async () => (await commands()).filter((c) => c === "Cut&Input=#5").length >= 2, true);
  await breathe();
  await press("g");
  await until(state, "idle");
});

test("hẹn giờ tự phát", async () => {
  await button("Hẹn giờ").click();
  const at = new Date(Date.now() + 4000);
  await dialog().getByLabel("Giờ phát").fill(at.toTimeString().slice(0, 8));
  await shot("p9-hen-gio");
  await button("Đặt hẹn giờ").click();
  await bar().getByText(/còn 00:0/).waitFor();
  await shot("p10-dem-nguoc-hen-gio");
  for (let i = 0; (await state()) !== "running"; i++) {
    assert.ok(i < 80, "quá giờ mà chưa phát");
    await new Promise((ok) => setTimeout(ok, 100));
  }
  assert.ok(Math.abs(Date.now() - at.setMilliseconds(0)) < 700, `lệch ${Date.now() - at} ms`);
  assert.equal(await running(), "Một");
  await button("Hẹn giờ").waitFor();
  await button("Chuyển sang giao diện sáng").click();
  await shot("p11-giao-dien-sang");
  await button("Dừng").click();
});

test("nối vMix chưa được phép thì chỉ tập dượt, không gửi lệnh nào", async () => {
  await button("Máy vMix đang nối").click();
  await button("Ngắt kết nối vMix").click();
  await h.stopSim();
  await h.startSim("--no-push", "--as-real", "--version", "30.0.0.12");
  await connect();
  await bar().getByText("Khóa lệnh tới vMix này").waitFor();
  await page.locator("li .cue", { hasText: "Hai" }).locator(".cue-name").click();
  await press("p");
  await until(state, "holding");
  await shot("p12-khoa-vmix-that");
  await new Promise((ok) => setTimeout(ok, 500));
  assert.doesNotMatch(await h.requests(), /function/i);
  assert.equal(await page.locator(".item[data-problem]").count(), 0);
  await button("Dừng").click();
});

test("cho phép một vMix thật tại app, nhớ sau khi mở lại, khóa lại được ngay", async () => {
  const run = () => page.locator("li .cue", { hasText: "Hai" }).locator("[data-item]").first().click();
  const locked = () => bar().getByRole("button", { name: "Đang khóa lệnh tới vMix này" });
  // Đang phát thì chưa mở khóa được, kể cả khi gọi thẳng vào lõi.
  const vmix = { host: "127.0.0.1", port: HTTP, version: 30 };
  const allow = (vmix) => invoke("allow_vmix", { vmix }).then(() => null, (error) => /playing|changed|unsupported/.exec(String(error))?.[0]);
  await page.locator("li .cue", { hasText: "Hai" }).locator(".cue-name").click();
  await press("p");
  await until(state, "holding");
  assert.equal(await locked().count(), 0);
  assert.equal(await allow(vmix), "playing");
  await button("Dừng").click();
  assert.equal(await allow({ ...vmix, version: 29 }), "changed");

  // Một title tỷ số đang bật: mở khóa là nó được gửi ngay, nên hộp thoại phải nói trước và cho tắt.
  await invoke("title_edit", { edit: { type: "add", input: { key: `${KEY.slice(0, -1)}0f`, number: 15, title: "Bảng tỷ số", kind: "GT" } } });
  await until(async () => (await invoke("titles")).titles.map(({ target }) => target.on), [true]);
  await locked().click();
  await dialog().getByText("Gửi lệnh tới vMix thật?").waitFor();
  await dialog().getByText("Tắt 1 title tỷ số và ticker đang bật").waitFor();
  await dialog().getByText(`127.0.0.1:${HTTP}`).waitFor();
  await shot("p13-cho-phep-vmix-that");
  await button("Vẫn khóa", dialog()).click();
  await run();
  await see("Chưa cho phép gửi lệnh tới vMix này");
  await button("Đóng", page.locator(".toast")).click();
  assert.deepEqual(await commands(), []);

  await locked().click();
  await button("Cho phép gửi lệnh tới 127.0.0.1", dialog()).click();
  await page.locator(".statusbar").getByText("Gửi lệnh tới vMix thật").waitFor();
  await new Promise((ok) => setTimeout(ok, 400));
  assert.deepEqual(await commands(), [], "vừa mở khóa đã tự gửi lệnh");
  assert.equal((await invoke("titles")).titles[0].target.on, false);
  await run();
  await until(async () => (await commands()).length, 1);
  await shot("p14-da-cho-phep");

  await invoke("save_plan", { path: join(h.folder, "that.rmplan") });
  await h.killApp();
  await h.startApp();
  page = h.page;
  await page.locator(".statusbar").getByText("Gửi lệnh tới vMix thật").waitFor({ timeout: 15000 });
  await button("Máy vMix đang nối").click();
  await button("Khóa lại vMix này").click();
  await page.locator(".statusbar").getByText("Gửi lệnh tới vMix thật").waitFor({ state: "detached" });
  assert.deepEqual((await invoke("settings")).allowedVmix, []);
  await invoke("open_plan", { path: join(h.folder, "that.rmplan") });
  await run();
  await see("Chưa cho phép gửi lệnh tới vMix này");
  assert.equal((await commands()).length, 1);
});

test("nhật ký ghi lại cue và lệnh", async () => {
  const [file] = readdirSync(join(h.folder, "logs"));
  const lines = readFileSync(join(h.folder, "logs", file), "utf8").trim().split("\n").map((line) => JSON.parse(line));
  const seen = (event, check = () => true) => lines.some((line) => line.event === event && check(line));
  assert.ok(seen("cue", (l) => l.name === "Phỏng vấn" && l.number === 2));
  assert.ok(seen("command", (l) => l.outcome === "done" && l.request === `Function=Cut&Input=${KEY}2`));
  assert.ok(seen("command", (l) => l.outcome === "rejected" && l.detail.includes("HamLa")));
  assert.ok(seen("command", (l) => l.outcome === "locked"));
  for (const event of ["go", "pause", "resume", "stop", "alarm", "end"]) assert.ok(seen(event), event);
  assert.match(lines[0].at, /^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d{3}$/);
});
