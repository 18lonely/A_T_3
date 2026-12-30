// Web Controller: bật trong app thật, mở trang bằng trình duyệt ở cỡ iPad, chỉ qua 127.0.0.1.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { createServer } from "node:net";
import { networkInterfaces } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";
import { harness, until } from "./app.mjs";
import { closeWindow, shown } from "./win.mjs";

const HTTP = 19488;
const PUSH = 19489;
const WEB = 19490;
const PIN = "482913";
const h = harness({ http: HTTP, cdp: 20733, push: PUSH });
const { shot } = h;
const KEY = "5e1f0000-0000-4000-8000-0000000000";
const LANDSCAPE = { width: 1180, height: 820 };
const PORTRAIT = { width: 820, height: 1180 };
let page;
let browser;
let left;
let right;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const commands = async () => {
  const text = await (await fetch(`http://127.0.0.1:${HTTP}/_commands`)).text();
  const lines = text.split("\n").filter((line) => line && !line.includes("SnapshotInput"));
  return lines.map((line) => line.replace(/^\d+ Function=/, "").replaceAll(KEY, "#"));
};
const last = async () => (await commands()).at(-1);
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
const cue = (name, length, after, items, color = null) => ({ id: "", name, length, after, items, color });
const snap = async (tablet, name) => process.env.SHOTS && tablet.screenshot({ path: join(process.env.SHOTS, `${name}.png`) });

async function openTablet(viewport) {
  const context = await browser.newContext({ viewport, hasTouch: true, isMobile: true, deviceScaleFactor: 2 });
  const tablet = await context.newPage();
  tablet.setDefaultTimeout(6000);
  await tablet.goto(`http://127.0.0.1:${WEB}/`);
  return tablet;
}
const signIn = async (tablet, pin) => {
  for (const digit of pin) await button(digit, tablet).tap();
  await button("Vào", tablet).tap();
};
const go = (tablet) => tablet.getByRole("button", { name: "GO", exact: true });
const open = (tablet, name) => tablet.locator(".pages").getByRole("button", { name, exact: true }).tap();
const state = async () => (await invoke("playback")).state;
const answers = (host, path = "/api/info") =>
  fetch(`http://${host}:${WEB}${path}`, { signal: AbortSignal.timeout(1500) }).then((r) => r.status, () => 0);

before(async () => {
  browser = await chromium.launch({ channel: "msedge" });
  await h.startSim("--push-port", PUSH, "--version", "30.0.0.12");
  await h.startApp();
  page = h.page;
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
  await until(async () => (await invoke("connection")).liveTally, true);
  await invoke("create_plan", { name: "Đêm nhạc", date: "2026-12-28" });
  const cues = [
    cue("Mở màn", 2, "waitGo", [command("Cut", 1, "Cam 1 · Toàn cảnh"), command("PreviewInput", 6, "Hình hiệu mở đầu.mp4")], "blue"),
    cue("Phỏng vấn khách mời", 2, "waitGo", [command("Cut", 2, "Cam 2 · Dẫn chương trình"), command("Cut", 3, "Cam 3 · Khách mời"), command("Cut", 7, "Phóng sự")], "amber"),
    cue("Quảng cáo", 2, "waitGo", [command("Cut", 8, "Quảng cáo giữa giờ")], "violet"),
    cue("Kết", 60, "continue", [command("Cut", 1, "Cam 1 · Toàn cảnh")]),
  ];
  for (const [at, cue] of cues.entries()) await invoke("edit_plan", { edit: { type: "insertCue", at, cue } });
});
after(async () => {
  await browser?.close();
  await h.stopAll();
});

test("mặc định tắt, phải đặt PIN mới bật được, và chỉ mở trên máy này", async () => {
  const web = await invoke("web");
  assert.deepEqual(web.settings, { enabled: false, lan: false, port: 8570 });
  assert.equal(web.running, false);
  await button("Cài đặt").click();
  await page.getByRole("tab", { name: "Web Controller" }).click();
  await page.getByText("Web Controller đang tắt.").waitFor();
  assert.equal(await page.getByLabel("Bật Web Controller").isDisabled(), true);
  await page.getByLabel("PIN, từ 4 đến 8 số").fill("12");
  assert.equal(await button("Đặt PIN").isDisabled(), true);
  await page.getByLabel("PIN, từ 4 đến 8 số").fill(PIN);
  await button("Đặt PIN").click();
  await page.getByText("Đã lưu PIN.").waitFor();
  await page.getByLabel("Cổng").fill(String(WEB));
  await button("Áp dụng").click();
  assert.equal(await answers("127.0.0.1"), 0, "chưa bật thì không mở cổng");
  await page.getByLabel("Bật Web Controller").check();
  await page.getByText("Đang chạy, có 0 thiết bị kết nối").waitFor();
  await page.getByText(`http://127.0.0.1:${WEB}/`).waitFor();
  assert.equal(await page.locator(".qr").count(), 0, "chỉ mở trên máy này thì mã QR vô ích");
  await shot("w1-cai-dat");
  assert.equal(await answers("127.0.0.1"), 200);
  // Địa chỉ của chính máy này trong mạng LAN cũng không vào được.
  const lan = Object.values(networkInterfaces()).flat().filter((i) => i.family === "IPv4" && !i.internal);
  for (const { address } of lan) assert.equal(await answers(address), 0, address);
  // PIN không nằm ở đâu dạng đọc được.
  for (const file of readdirSync(h.folder).filter((name) => /\.(toml|json)$/.test(name))) {
    assert.ok(!readFileSync(join(h.folder, file), "utf8").includes(PIN), file);
  }
  await button("Đóng", page.locator("dialog footer")).click();
});

test("cổng đang bận thì báo rõ và đề nghị cổng khác", async () => {
  const holder = createServer().listen(0, "127.0.0.1");
  await new Promise((ok) => holder.once("listening", ok));
  const { port } = holder.address();
  // Ca này hỏng giữa chừng thì cổng vẫn phải được nhả, nếu không cả bộ thử treo lại.
  holder.unref();
  await invoke("set_web", { settings: { enabled: true, lan: false, port } });
  await page.getByText(`Cổng ${port} đang có chương trình khác dùng`).waitFor();
  const { error, suggestedPort, running } = await invoke("web");
  assert.deepEqual([error, running], ["portBusy", false]);
  assert.ok(suggestedPort > port);
  holder.close();
  await invoke("set_web", { settings: { enabled: true, lan: false, port: WEB } });
  await page.getByText("Web Controller · 0 thiết bị").waitFor();
});

test("nhập PIN một lần, sai thì nói còn mấy lần", async () => {
  left = await openTablet(LANDSCAPE);
  await left.getByText("Nhập PIN đã đặt trong app").waitFor();
  await snap(left, "w2-nhap-pin");
  await signIn(left, "0000");
  await left.getByText("PIN chưa đúng. Còn 4 lần trước khi bị khóa.").waitFor();
  await signIn(left, PIN);
  await left.getByText("Đêm nhạc").waitFor();
  await page.getByText("Web Controller · 1 thiết bị").waitFor();
  // Mở lại trang thì không phải nhập lại.
  await left.reload();
  await left.getByText("Đêm nhạc").waitFor();
  right = await openTablet(PORTRAIT);
  await signIn(right, PIN);
  await right.getByText("Đêm nhạc").waitFor();
  await page.getByText("Web Controller · 2 thiết bị").waitFor();
});

test("nút lệnh: chạm là chạy, chạm đúp chỉ một lần, giữ thì mở menu, khung tally theo vMix", async () => {
  const cam3 = left.locator(".fire", { hasText: "Cam 3" });
  await cam3.tap();
  await until(last, "Cut&Input=#03");
  await cam3.locator('.item-tally[data-tally="program"]').waitFor();
  const before = (await commands()).length;
  const clip = left.locator(".fire", { hasText: "Phóng sự" });
  const box = await clip.boundingBox();
  const at = [box.x + box.width / 2, box.y + box.height / 2];
  // Giữ ngón tay hơn nửa giây.
  const touch = await left.context().newCDPSession(left);
  await touch.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at[0], y: at[1] }] });
  await left.getByRole("dialog").waitFor();
  await touch.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await left.waitForTimeout(300);
  assert.equal((await commands()).length, before, "giữ nút thì không chạy lệnh");
  await snap(left, "w3-giu-nut");
  await button("Phát lại từ đầu", left).tap();
  await until(last, "Restart&Input=#07");
  assert.equal((await commands()).length, before + 1);
  await clip.dblclick();
  await left.waitForTimeout(400);
  assert.equal((await commands()).length, before + 2);
  // Sửa trong app thì máy tính bảng thấy ngay, và hoàn tác được trong app.
  const { plan } = await invoke("plan");
  await invoke("edit_plan", { edit: { type: "updateCue", cue: { ...plan.cues[3], name: "Chào kết" } } });
  await left.getByText("Chào kết").waitFor();
  await right.getByText("Chào kết").waitFor();
});

test("hai máy cùng bấm GO chỉ đi một cue, đồng hồ hai máy và app khớp nhau", async () => {
  await go(left).tap();
  await until(state, "holding");
  await left.locator(".transport .hold").waitFor();
  await right.locator(".transport .hold").waitFor();
  await snap(left, "w4-cho-go");
  await Promise.all([go(left).tap(), go(right).tap()]);
  await left.getByText("2/4 · Phỏng vấn khách mời").waitFor();
  await until(state, "holding");
  const held = (await invoke("playback")).cue;
  const { plan } = await invoke("plan");
  assert.equal(plan.cues.findIndex((c) => c.id === held), 1);
  // Cue dài để so đồng hồ.
  await left.locator('[data-cue]').nth(3).getByRole("button", { name: "Phát từ cue 4" }).tap();
  await left.getByText("Bấm lần nữa").waitFor();
  await left.locator('[data-cue]').nth(3).getByRole("button", { name: "Phát từ cue 4" }).tap();
  await left.getByText("4/4 · Chào kết").waitFor();
  await right.getByText("4/4 · Chào kết").waitFor();
  // Cửa sổ app có thể vẽ sau hai máy kia một nhịp.
  await until(async () => /^(1:00|0:5\d|01:00|00:5\d)$/.test(await page.evaluate(() => document.querySelector(".now-time")?.textContent ?? "")), true);
  const read = () => document.querySelector(".now-time").textContent;
  // Đọc cùng một lúc ở ba nơi: số giây có thể đang chuyển, nên lấy vài lần và so lần khớp nhất.
  const worst = [];
  for (let i = 0; i < 8; i++) {
    const seconds = (text) => text.split(":").reduce((sum, part) => sum * 60 + Number(part), 0);
    const times = (await Promise.all([page.evaluate(read), left.evaluate(read), right.evaluate(read)])).map(seconds);
    worst.push(Math.max(...times) - Math.min(...times));
    await page.waitForTimeout(130);
  }
  assert.ok(Math.max(...worst) <= 1 && worst.filter((d) => d === 0).length >= 5, worst.join());
  await left.getByRole("button", { name: "Dừng", exact: true }).tap();
  await until(state, "idle");
});

test("cue Chờ GO đang chạy thì hai máy cùng bấm GO sớm cũng chỉ đi một cue", async () => {
  const { plan } = await invoke("plan");
  const lengthen = (length) => invoke("edit_plan", { edit: { type: "updateCue", cue: { ...plan.cues[0], length } } });
  await lengthen(60);
  await go(left).tap();
  await until(state, "running");
  await left.getByText("1/4 · Mở màn").waitFor();
  await right.getByText("1/4 · Mở màn").waitFor();
  await until(() => go(right).isEnabled(), true);
  await left.waitForTimeout(350);
  await Promise.all([go(left).tap(), go(right).tap()]);
  await left.getByText("2/4 · Phỏng vấn khách mời").waitFor();
  await left.waitForTimeout(200);
  assert.equal((await invoke("playback")).cue, plan.cues[1].id);
  await left.getByRole("button", { name: "Dừng", exact: true }).tap();
  await until(state, "idle");
  await lengthen(plan.cues[0].length);
  // Máy thứ hai phải thấy đã dừng, và quá thời gian chống bấm đúp, thì GO kế tiếp mới là bắt đầu phát.
  await right.locator('.transport[data-state="idle"]').waitFor();
  await right.waitForTimeout(350);
});

test("đóng cửa sổ chính thì máy tính bảng vẫn điều khiển được show", async () => {
  await go(right).tap();
  await until(state, "holding");
  await closeWindow(h.app.pid);
  await until(async () => (await shown(h.app.pid)).main, false);
  const before = (await commands()).length;
  await go(right).tap();
  await right.getByText("2/4 · Phỏng vấn khách mời").waitFor();
  await until(async () => (await commands()).length > before, true);
  await button("Chờ", right).tap();
  await until(async () => (await invoke("plan")).plan.cues[1].after, "continue");
  await right.getByRole("button", { name: "Dừng", exact: true }).tap();
  await until(state, "idle");
  await invoke("open_main");
  await until(async () => (await shown(h.app.pid)).main, true);
});

test("CTRL, OVL, CAT, replay chạy từ máy tính bảng", async () => {
  await open(left, "OVL");
  await invoke("edit_plan", {
    edit: { type: "setOverlays", overlays: { auto: true, channels: [{ channel: 2, active: false, mode: "always", input: command("Cut", 14, "Bảng tên · Khách mời").input }], extras: [{ channel: 3, input: command("Cut", 15, "Bảng tỷ số").input }, { channel: 3, input: command("Cut", 16, "Tin chạy").input }] } },
  });
  await button("Bật ngay kênh 2", left).tap();
  await until(last, "OverlayInput2In&Input=#0e");
  await button("Tắt ngay kênh 2", left).waitFor();
  // Overlay thêm: hai dòng chung kênh thay nhau, máy tính bảng thấy ngay dòng app vừa thêm.
  await button("Bật ngay “Bảng tỷ số” ở kênh 3", left).tap();
  await until(last, "OverlayInput3In&Input=#0f");
  await button("Tắt ngay “Bảng tỷ số” ở kênh 3", left).waitFor();
  await left.waitForTimeout(450);
  await button("Bật ngay “Tin chạy” ở kênh 3", left).tap();
  await until(last, "OverlayInput3In&Input=#10");
  await button("Bật ngay “Bảng tỷ số” ở kênh 3", left).waitFor();
  await snap(left, "w5-ovl");
  await left.waitForTimeout(450);
  await button("Tắt ngay “Tin chạy” ở kênh 3", left).tap();
  await until(last, "OverlayInput3Out");
  await open(left, "CAT");
  await button("Đỏ", left).tap();
  await until(last, "SelectCategory&Value=Red");
  await snap(left, "w6-cat");

  await open(left, "CTRL");
  const fader = left.getByRole("slider", { name: "Âm lượng Master" });
  await fader.scrollIntoViewIfNeeded();
  const box = await fader.boundingBox();
  const touch = await left.context().newCDPSession(left);
  const point = (y) => [{ x: box.x + box.width / 2, y }];
  await touch.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: point(box.y + 30) });
  for (let i = 1; i <= 20; i++) await touch.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: point(box.y + 30 + i * 4) });
  await touch.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  const shownLevel = await fader.getAttribute("aria-valuenow");
  assert.ok(Number(shownLevel) > 40 && Number(shownLevel) < 75, shownLevel);
  await until(last, `SetMasterVolume&Value=${shownLevel}`);
  await until(async () => (await invoke("connection")).vmix.buses[0].volume, Number(shownLevel));
  await left.getByRole("button", { name: "REC: Đang tắt" }).tap();
  await left.waitForTimeout(450);
  await button("Bắt đầu ghi hình", left).tap();
  await left.getByRole("button", { name: "REC: Đang ghi" }).waitFor();
  await snap(left, "w7-ctrl");

  await open(left, "Replay nhanh");
  await left.getByRole("button", { name: /^REPLAY REC/ }).tap();
  await left.waitForTimeout(450);
  await button("Bắt đầu ghi replay", left).tap();
  await button("Phát lại Camera 2, 10 giây vừa qua", left).tap();
  await until(last, "ReplayPlayLastEventToOutput&Channel=A");
  await snap(left, "w8-replay-nhanh");
  await open(left, "REPLAY");
  await button("50%", left).tap();
  await until(last, "ReplaySetSpeed&Value=0.5");
  await left.locator(".screen-row", { hasText: "50%" }).waitFor();
  await snap(left, "w9-replay");
});

test("mọi vùng chạm đủ lớn và không tràn ngang, iPad ngang và dọc, tối và sáng", async () => {
  const sizes = { ngang: LANDSCAPE, doc: PORTRAIT, "mini-ngang": { width: 1024, height: 768 }, "mini-doc": { width: 768, height: 1024 } };
  const small = (tablet) =>
    tablet.evaluate(() => {
      const seen = [...document.querySelectorAll('button, select, [role="slider"], input')].filter((el) => el.checkVisibility());
      return seen
        .map((el) => [el.getAttribute("aria-label") || el.textContent.slice(0, 30), el.getBoundingClientRect()])
        .filter(([, box]) => box.width < 44 || box.height < 44)
        .map(([name, box]) => `${name} ${Math.round(box.width)}×${Math.round(box.height)}`);
    });
  for (const [name, size] of Object.entries(sizes)) {
    await right.setViewportSize(size);
    for (const id of ["Cue", "Replay nhanh", "REPLAY", "CTRL", "OVL", "CAT"]) {
      await open(right, id);
      if (id === "CTRL" && !(await right.locator(".output-sources").count())) await button("Nguồn của các đầu ra", right).tap();
      if (id === "Cue") {
        if (!(await button("Màu cue", right).count())) await button("Hiển thị", right).tap();
        await button("8", right.locator(".page-tools")).tap();
      }
      assert.deepEqual(await small(right), [], `${name} ${id}`);
      const wide = await right.evaluate(() => {
        const main = document.querySelector(".page");
        return [document.documentElement.scrollWidth - innerWidth, main.scrollWidth - main.clientWidth];
      });
      assert.deepEqual(wide, [0, 0], `${name} ${id} tràn ngang`);
      // GO và đồng hồ luôn nằm trong màn hình.
      const goBox = await go(right).boundingBox();
      assert.ok(goBox.y >= 0 && goBox.y + goBox.height < 200, `${name} ${id}`);
      if (id === "Cue") await button("4", right.locator(".page-tools")).tap();
      if (name === "doc" || name === "mini-ngang") await snap(right, `w10-${name}-${id.replace(" ", "-")}`);
    }
  }
  await right.setViewportSize(PORTRAIT);
  await open(right, "Cue");
  await button("Hiển thị", right).tap();
  await button("Xuống hàng theo cue", right).tap();
  await button("Chuyển sang giao diện sáng", right).tap();
  await snap(right, "w11-lien-nhau-sang");
  await button("Xuống hàng theo cue", right).tap();
  await button("Hiển thị", right).tap();
  await snap(right, "w12-cue-sang");
  await open(right, "CTRL");
  await snap(right, "w13-ctrl-sang");
});

test("mất kết nối thì chuyển xám và khóa, có lại thì tự nối, không phải nhập PIN", async () => {
  await invoke("set_web", { settings: { enabled: false, lan: false, port: WEB } });
  await left.getByText("Mất kết nối với app").waitFor({ timeout: 8000 });
  assert.equal(await left.locator(".tablet-body").evaluate((el) => el.inert), true);
  await snap(left, "w14-mat-ket-noi");
  assert.equal(await answers("127.0.0.1"), 0);
  await invoke("set_web", { settings: { enabled: true, lan: false, port: WEB } });
  await left.locator('.tablet[data-link="live"]').waitFor({ timeout: 8000 });
  await until(async () => (await invoke("web")).devices, 2);
});

test("vMix mất kết nối thì máy tính bảng nói lý do", async () => {
  await h.stopSim();
  await left.getByText("Chưa kết nối vMix nên chưa điều khiển được.").first().waitFor({ timeout: 15000 });
  await open(left, "Cue");
  assert.equal(await left.locator(".fire").first().isDisabled(), true);
  assert.equal(await left.locator(".item-tally").count(), 0);
});

test("đổi PIN thì mọi máy phải nhập lại, nhật ký ghi đúng nguồn và không có PIN", async () => {
  assert.equal(await invoke("set_web_pin", { pin: "7777" }), true);
  await left.getByText("Nhập PIN đã đặt trong app").waitFor({ timeout: 8000 });
  await right.getByText("Nhập PIN đã đặt trong app").waitFor({ timeout: 8000 });
  await signIn(left, "7777");
  await left.getByText("Đêm nhạc").waitFor();
  const [file] = readdirSync(join(h.folder, "logs"));
  const text = readFileSync(join(h.folder, "logs", file), "utf8");
  assert.ok(!text.includes(PIN) && !text.includes("7777"));
  const rows = text.trim().split("\n").map((line) => JSON.parse(line));
  const source = (check) => rows.find(check)?.source;
  assert.equal(source((row) => row.function === "SelectCategory"), "tablet");
  assert.equal(source((row) => row.event === "go"), "tablet");
  assert.equal(source((row) => row.function === "QuickReplay"), "tablet");
  assert.equal(source((row) => row.function === "SetVolume"), "tablet");
  await button("Nhật ký").click();
  await page.getByRole("cell", { name: "Máy tính bảng" }).first().waitFor();
  await shot("w15-nhat-ky");
});
