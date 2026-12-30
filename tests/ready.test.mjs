// Kiểm tra trước giờ phát, gói thử vMix, bấm GO liên tiếp và giảm chuyển động trên EXE thật, chỉ với vMix
// giả lập. Cần build trước: npm run build:debug
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";

const HTTP = 23288;
const PUSH = 23289;
const h = harness({ http: HTTP, cdp: 23333, push: PUSH });
const { shot } = h;
const KEY = "5e1f0000-0000-4000-8000-00000000000";
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const check = (id) => dialog().locator(`[data-check="${id}"]`);
const ok = (id) => check(id).getAttribute("data-ok");
const wait = (ms) => new Promise((done) => setTimeout(done, ms));
const commands = async () => {
  const text = await (await fetch(`http://127.0.0.1:${HTTP}/_commands`)).text();
  const lines = text.split("\n").filter((line) => line.includes("Function=Cut"));
  return lines.map((line) => Number(line.at(-1)));
};
const cut = (number, title) => ({
  id: "", label: "", type: "vmix", function: "Cut",
  input: { key: `${KEY}${number}`, number, title, kind: "Capture" },
  params: {}, holdMs: null, asText: false,
});
const cue = (name, length, after, items) => ({ id: "", name, length, after, items });
async function open(cues) {
  await invoke("create_plan", { name: "Thử", date: "2026-12-30" });
  for (const [at, cue] of cues.entries()) await invoke("edit_plan", { edit: { type: "insertCue", at, cue } });
  await until(() => page.locator(".timeline li").count(), cues.length);
}
async function openChecks() {
  await button("Tiện ích").click();
  await button("Kiểm tra trước giờ phát…").click();
  await dialog().waitFor();
}

before(async () => {
  await h.startSim("--push-port", PUSH);
  await h.startApp();
  page = h.page;
});
after(h.stopAll);

test("danh sách kiểm nêu đúng chỗ thiếu, sửa xong thì đổi theo ngay", async () => {
  await open([
    cue("Mở màn", 10, "continue", [cut(1, "Cam 1")]),
    cue("Khách lạ", 10, "continue", [{ ...cut(9, "Cam lạ"), input: { key: "khong-co", number: 99, title: "Cam lạ", kind: "Capture" } }]),
    cue("Trôi", 0, "continue", []),
  ]);
  await openChecks();
  assert.deepEqual([await ok("vmix"), await ok("sending"), await ok("inputs"), await ok("mock")], ["false", "null", "null", "true"]);
  await button("Kết nối", check("vmix")).click();
  await dialog().getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối", dialog()).click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
  await page.keyboard.press("Escape");

  await openChecks();
  await until(() => ok("vmix"), "true");
  assert.deepEqual([await ok("sending"), await ok("inputs"), await ok("lengths"), await ok("overlays"), await ok("awake")], ["true", "false", "false", "true", "false"]);
  await dialog().getByText("Còn 3 mục cần xem.").waitFor();
  await shot("s1-kiem-tra");
  await button("Bật", check("awake")).click();
  await until(() => ok("awake"), "true");
  await button("3. Trôi", dialog()).click();
  await dialog().getByLabel("Thời lượng").fill("5");
  await button("Lưu", dialog()).click();
  await openChecks();
  assert.equal(await ok("lengths"), "true");
  await button("2. Khách lạ", dialog()).click();
  await dialog().getByText("Cue 2").waitFor();
  await page.keyboard.press("Escape");
  await invoke("undo");
  const { plan } = await invoke("plan");
  await invoke("edit_plan", { edit: { type: "updateCue", cue: { ...plan.cues[1], items: [cut(2, "Cam 2")] } } });
  await invoke("edit_plan", { edit: { type: "updateCue", cue: { ...plan.cues[2], length: 5 } } });
  await openChecks();
  await dialog().getByText("Sẵn sàng phát.").waitFor();
  await shot("s2-san-sang");
  await button("Đóng", dialog().locator(".dialog-actions")).click();
});

test("gói thử vMix có đủ phần và không còn tên input", async () => {
  await invoke("run_command", { item: cut(2, "Cam 2") });
  await button("Cài đặt").click();
  await dialog().getByRole("tab", { name: "vMix", exact: true }).click();
  const path = join(h.folder, "goi-thu.zip");
  await h.pick(path);
  await button("Xuất gói thử vMix…", dialog()).click();
  await dialog().getByText("Đã xuất goi-thu.zip.").waitFor();
  await shot("s3-goi-thu");
  await page.keyboard.press("Escape");
  assert.ok(existsSync(path) && readFileSync(path).subarray(0, 2).toString() === "PK");
  const tar = join(process.env.SystemRoot, "System32", "tar.exe");
  const run = (...args) => spawnSync(tar, args, { encoding: "utf8" }).stdout;
  const names = run("-tf", path).trim().split(/\r?\n/);
  assert.deepEqual(names.slice(0, 2), ["thong-tin.txt", "vmix.xml"]);
  const all = names.map((name) => run("-xOf", path, name)).join("\n");
  assert.match(all, /App: \d+\.\d+/);
  assert.match(all, /Function=Cut&Input=5e1f0000/);
  const { vmix } = await invoke("connection");
  const left = vmix.inputs.map((input) => input.title).filter((title) => title.includes(" ") && all.includes(title));
  assert.deepEqual(left, []);
});

test("bấm GO dồn dập không nhảy cóc, và lệnh tới vMix không bị hiệu ứng làm chậm", async () => {
  // Cue 0 giây chờ GO: mỗi lần GO chỉ được đi đúng một cue.
  const order = [1, 2, 3, 1, 2, 3, 1, 2, 3, 1, 2, 3];
  await open(order.map((number, index) => cue(`Cue ${index + 1}`, 0, "waitGo", [cut(number, `Cam ${number}`)])));
  const before = (await commands()).length;
  const sent = async () => (await commands()).slice(before);
  await page.keyboard.press("p");
  await until(sent, [1]);
  await wait(400);
  for (let i = 0; i < 10; i++) await page.keyboard.press("g");
  await wait(500);
  const burst = await sent();
  assert.ok(burst.length >= 2 && burst.length <= 4, `10 lần bấm liền đi ${burst.length - 1} cue`);
  assert.deepEqual(burst, order.slice(0, burst.length));

  const slow = [];
  for (let at = burst.length; at < order.length; at++) {
    const start = performance.now();
    await page.keyboard.press("g");
    while ((await sent()).length <= at) {
      assert.ok(performance.now() - start < 1500, `GO thứ ${at} không đi`);
      await wait(4);
    }
    slow.push(performance.now() - start);
    await wait(400);
  }
  assert.deepEqual(await sent(), order);
  slow.sort((a, b) => a - b);
  console.log(`GO tới vMix: giữa ${slow[slow.length >> 1].toFixed(0)} ms, chậm nhất ${slow.at(-1).toFixed(0)} ms`);
  assert.ok(slow.at(-1) < 200, `${slow.at(-1)} ms`);
  await button("Dừng", page.locator(".playback")).click();
});

test("Windows bật giảm chuyển động thì bỏ co giãn và trượt, vẫn mờ dần", async () => {
  const read = () =>
    page.evaluate(() => {
      const root = getComputedStyle(document.documentElement);
      const go = getComputedStyle(document.querySelector(".go"));
      return {
        // Bản dựng rút gọn cách viết số, nên so theo giá trị.
        nhấn: parseFloat(root.getPropertyValue("--press-scale")),
        menu: parseFloat(root.getPropertyValue("--menu-scale")),
        hộp: parseFloat(root.getPropertyValue("--dialog-shift")),
        trượt: parseFloat(root.getPropertyValue("--slide-time")) > 0,
        go: go.transitionDuration,
      };
    });
  /** Hộp thoại dời bao nhiêu pixel từ lúc vừa mở tới lúc yên, và có mờ dần vào không. */
  const opening = async () => {
    const seen = await page.evaluate(async () => {
      document.querySelector('[aria-label="Cài đặt"]').click();
      let box;
      while (!(box = document.querySelector("dialog[open]"))) await new Promise(requestAnimationFrame);
      const read = () => [box.getBoundingClientRect().top, Number(getComputedStyle(box).opacity)];
      const first = read();
      await new Promise((done) => setTimeout(done, 400));
      return [first, read()];
    });
    await page.keyboard.press("Escape");
    await page.locator("dialog[open]").waitFor({ state: "detached" });
    const [[top, opacity], [end, full]] = seen;
    assert.equal(full, 1);
    return { dời: Math.abs(top - end) > 1, mờ: opacity < 0.9 };
  };
  assert.deepEqual(await read(), { nhấn: 0.97, menu: 0.9, hộp: 8, trượt: true, go: "0s" });
  assert.deepEqual(await opening(), { dời: true, mờ: true });
  await page.emulateMedia({ reducedMotion: "reduce" });
  assert.deepEqual(await read(), { nhấn: 1, menu: 1, hộp: 0, trượt: false, go: "0s" });
  assert.deepEqual(await opening(), { dời: false, mờ: true });
  await page.emulateMedia({ reducedMotion: null });
});
