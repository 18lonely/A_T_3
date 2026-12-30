// Xuất Companion: màn xem trước, cấu trúc file theo Companion 5.1.5, và gọi thử mọi địa chỉ trong
// file vào app thật, đúng cách module generic-http 3.2.0 gọi. Không cài hay chạy Companion.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";

const HTTP = 19988;
const PUSH = 19989;
const WEB = 19990;
const DEVICES = 19991;
const PIN = "482913";
const h = harness({ http: HTTP, cdp: 21233, push: PUSH });
const { shot } = h;
const KEY = "5e1f0000-0000-4000-8000-0000000000";
const MODELS = { mini: [2, 3, []], standard: [3, 5, []], xl: [4, 8, []], plus: [2, 4, [0, 1, 2, 3]], plusXl: [4, 9, [0, 2, 3, 5, 6, 8]] };
const KINDS = ["cue", "play", "replay", "ptz", "ovl", "cat", "ctrl"];
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const invoke = (command, args) => page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const commands = async () => {
  const text = await (await fetch(`http://127.0.0.1:${HTTP}/_commands`)).text();
  return text.split("\n").filter(Boolean).map((line) => line.replace(/^\d+ Function=/, "").replaceAll(KEY, "#"));
};
const input = (number, title) => ({ key: `${KEY}${number.toString(16).padStart(2, "0")}`, number, title, kind: "Capture" });
const command = (name, number, title) => ({ id: "", label: "", type: "vmix", function: name, input: input(number, title), params: {}, holdMs: 0, asText: false });
const exportTo = async (name, options, base = `http://127.0.0.1:${WEB}`, pin = null) => {
  const path = join(h.folder, name);
  await invoke("export_companion", { path, options, base, pin });
  return JSON.parse(readFileSync(path, "utf8"));
};
const all = (model) => ({ model, pages: KINDS, warnSeconds: 10 });

before(async () => {
  await h.startDevices(DEVICES);
  await h.startSim("--push-port", PUSH, "--version", "30.0.0.12");
  await h.startApp();
  page = h.page;
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
  await invoke("create_plan", { name: "Đêm nhạc", date: "2026-12-29" });
  const cues = [
    ["Mở màn", "blue", [command("Cut", 1, "Cam 1 · Toàn cảnh"), command("PreviewInput", 6, "Hình hiệu mở đầu.mp4")]],
    ["Phỏng vấn khách mời đường dài", "amber", [command("Fade", 2, "Cam 2 · Dẫn chương trình"), command("OverlayInput2In", 14, "Bảng tên · Khách mời")]],
    ["Chào kết", null, [command("Cut", 3, "Cam 3 · Khách mời")]],
  ];
  for (const [at, [name, color, items]] of cues.entries()) {
    await invoke("edit_plan", { edit: { type: "insertCue", at, cue: { id: "", name, length: 60, after: "continue", items, color } } });
  }
  const channel = (channel, number, title) => ({ channel, active: false, mode: "always", input: input(number, title) });
  await invoke("edit_plan", { edit: { type: "setOverlays", overlays: { auto: true, channels: [channel(1, 11, "Logo"), channel(2, 14, "Bảng tên")], extras: [{ channel: 3, input: input(14, "Khách A") }, { channel: 3, input: input(15, "Khách B") }] } } });
  await invoke("edit_plan", { edit: { type: "setCategoryLabels", labels: { Red: "Khẩn", Custom2: "Khách mời" } } });
  const camera = { id: "a", name: "Cam sân khấu", speed: 60, presets: [{ number: 2, name: "Ghế MC", input: null }], light: "off", tallyInput: null, green: false };
  camera.link = { type: "visca", wire: "tcp", host: "127.0.0.1", port: h.ports.tcp, address: 1, firstPreset: 1 };
  await invoke("set_ptz_setup", { setup: { cameras: [camera] } });
  assert.equal(await invoke("set_web_pin", { pin: PIN }), true);
  await invoke("set_web", { settings: { enabled: true, lan: false, port: WEB } });
});
after(() => h.stopAll());

test("màn xuất: xem trước theo mẫu, deck nhỏ không có PTZ, nói rõ về nút camera và PIN", async () => {
  await page.getByText("Web Controller · 0 thiết bị").waitFor();
  await button("Xuất").click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("tab", { name: "Companion" }).click();
  await dialog.getByText("Companion 5.1.5", { exact: false }).waitFor();
  await dialog.locator(".deck img").first().waitFor();
  assert.equal(await dialog.locator(".deck > span").count(), 15);
  await dialog.getByText("chỉ nhích một nấc mỗi lần bấm", { exact: false }).waitFor();
  await shot("c1-tieu-chuan");
  const model = dialog.getByLabel("Mẫu Stream Deck");
  for (const [name, [rows, columns, knobs]] of Object.entries(MODELS)) {
    await model.selectOption(name);
    await until(() => dialog.locator(".deck > span").count(), rows * columns + knobs.length);
    const ptz = rows >= 3 && columns >= 5;
    await until(() => dialog.getByLabel("PTZ", { exact: true }).isDisabled(), !ptz);
    const pictures = await dialog.locator(".deck img").evaluateAll(async (list) => {
      await Promise.all(list.map((img) => img.decode()));
      return list.every((img) => img.naturalWidth === 144 && img.naturalHeight === 144);
    });
    assert.ok(pictures, `${name}: ảnh phải là 144×144`);
    await shot(`c2-${name}`);
  }
  // Lật qua các trang tới PTZ.
  await model.selectOption("xl");
  const title = dialog.locator(".companion-preview header b");
  for (let i = 0; i < 12 && (await title.textContent()) !== "PTZ"; i++) {
    const before = await title.textContent();
    await button("Trang sau", dialog).click();
    await until(async () => (await title.textContent()) !== before, true);
  }
  await until(() => title.textContent(), "PTZ");
  // Tên trang và ảnh phải cùng một trang, kể cả khi lật nhanh.
  assert.equal(await dialog.locator(".deck img").count(), 30);
  await shot("c3-ptz");
  // Ghi PIN vào file thì phải tự gõ lại, và sai thì không ghi.
  await dialog.getByLabel("Ghi PIN vào file").check();
  await dialog.getByText("Ai có file này đều điều khiển được show", { exact: false }).waitFor();
  assert.equal(await button("Lưu cấu hình Companion", dialog).isDisabled(), true);
  await dialog.getByLabel("PIN đang dùng").fill("0000");
  await h.pick(join(h.folder, "sai-pin.companionconfig"));
  await button("Lưu cấu hình Companion", dialog).click();
  await dialog.getByText("PIN này không đúng").waitFor();
  assert.ok(!readdirSync(h.folder).includes("sai-pin.companionconfig"));
  await shot("c4-pin");
  await dialog.getByLabel("Để trống, tôi tự điền trong Companion").check();
  await h.pick(join(h.folder, "deck.companionconfig"));
  await button("Lưu cấu hình Companion", dialog).click();
  await page.getByText("deck.companionconfig").waitFor();
  const text = readFileSync(join(h.folder, "deck.companionconfig"), "utf8");
  assert.ok(!text.includes(PIN) && !text.includes("argon2"));
  assert.equal(Object.values(JSON.parse(text).instances)[0].secrets.authPassword, "");
});

/*
 * Kiểm cấu trúc theo mã nguồn công khai của Companion v5.1.5: `ExportModel.ts`, `ButtonModel.ts`,
 * `EntityModel.ts`, `StyleLayersModel.ts`, `Options.ts`, và các bước nhập trong `ImportFixup.ts`.
 */
const only = (value, keys, where) => assert.deepEqual(Object.keys(value).filter((key) => !keys.includes(key)), [], `${where}: khóa lạ`);
const option = (value, where, type) => {
  assert.deepEqual(Object.keys(value).sort(), ["isExpression", "value"], where);
  assert.equal(typeof value.isExpression, "boolean", where);
  assert.equal(typeof value.value, value.isExpression ? "string" : type, where);
};
/** Tùy chọn của từng hành động, theo `fields.js` của generic-http và `Internal/Surface.ts`. */
const ACTIONS = {
  post: { url: "string", body: "string", header: "string", contenttype: "string", jsonResultDataVariable: "string", result_stringify: "boolean", statusCodeVariable: "string" },
  set_page: { surfaceId: "string", page: "string" },
};
const IMAGE = { enabled: "boolean", opacity: "number", x: "number", y: "number", width: "number", height: "number", rotation: "number", base64Image: "string", halign: "string", valign: "string", fillMode: "string" };

function checkConfig(config, model) {
  const [rows, columns, knobs] = MODELS[model];
  assert.deepEqual([config.version, config.type, typeof config.companionBuild], [12, "full", "string"]);
  const [[connection, instance], ...others] = Object.entries(config.instances);
  assert.equal(others.length, 0);
  assert.deepEqual([instance.moduleId, instance.moduleVersionId, instance.updatePolicy, instance.lastUpgradeIndex, instance.enabled], ["generic-http", "3.2.0", "stable", 3, true]);
  assert.match(instance.label, /^[\w-]+$/);
  assert.deepEqual([instance.config.authType, instance.config.authUser], ["basic", "companion"]);
  const ids = new Set();
  const id = (value, where) => {
    assert.ok(typeof value === "string" && value && !ids.has(value), `${where}: mã trùng ${value}`);
    ids.add(value);
  };
  const actions = [];
  const pictures = [];
  const numbers = Object.keys(config.pages).map(Number);
  assert.deepEqual(numbers, numbers.map((_, index) => index + 1));
  for (const [number, sheet] of Object.entries(config.pages)) {
    only(sheet, ["id", "name", "controls", "gridSize"], `trang ${number}`);
    assert.deepEqual(sheet.gridSize, { minColumn: 0, maxColumn: columns - 1, minRow: 0, maxRow: rows - 1 + (knobs.length ? 2 : 0) });
    for (const [row, controls] of Object.entries(sheet.controls)) {
      for (const [column, control] of Object.entries(controls)) {
        const where = `${model} ${sheet.name} ${row}/${column}`;
        assert.ok(row < rows ? column < columns : knobs.includes(Number(column)) && row < rows + 2, where);
        assert.equal(control.type, "button-layered", where);
        only(control, ["type", "options", "style", "feedbacks", "steps", "localVariables"], where);
        only(control.options, ["stepProgression", "stepExpression", "rotaryActions", "canModifyStyleInApis", "notes"], where);
        assert.equal(control.options.stepProgression, "auto");
        const [canvas, image, ...rest] = control.style.layers;
        assert.deepEqual([canvas.type, image.type, rest.length], ["canvas", "image", 0], where);
        option(canvas.decoration, where, "string");
        assert.ok(["default", "topbar", "border", "none"].includes(canvas.decoration.value));
        for (const [name, type] of Object.entries(IMAGE)) option(image[name], `${where} ${name}`, type);
        assert.match(image.base64Image.value, /^data:image\/png;base64,/);
        assert.deepEqual(Object.keys(control.steps), ["0"], where);
        const { action_sets: sets, options } = control.steps["0"];
        assert.ok(Array.isArray(sets.down) && Array.isArray(sets.up), where);
        const held = Object.keys(sets).filter((key) => !["down", "up", "rotate_left", "rotate_right"].includes(key));
        // Bộ lệnh chạy khi còn giữ phải có mặt trong `runWhileHeld`, nếu không Companion chờ tới lúc thả.
        assert.deepEqual(held.map(Number), options.runWhileHeld, where);
        assert.equal("rotate_left" in sets, control.options.rotaryActions, where);
        for (const [set, list] of Object.entries(sets)) {
          for (const action of list) {
            id(action.id, where);
            assert.equal(action.type, "action");
            assert.equal(action.connectionId, action.definitionId === "set_page" ? "internal" : connection, where);
            const wanted = ACTIONS[action.definitionId];
            assert.deepEqual(Object.keys(action.options).sort(), Object.keys(wanted).sort(), where);
            for (const [name, type] of Object.entries(wanted)) option(action.options[name], `${where} ${name}`, type);
            if (action.definitionId === "set_page") {
              const by = /^\$\(this:page\) \+ (-?\d+)$/.exec(action.options.page.value);
              const target = Number(number) + Number(by[1]);
              assert.ok(target >= 1 && target <= numbers.length, `${where}: sang trang ${target}`);
            } else {
              // Module gộp chuỗi `$(…)` thành biến, nên nội dung không được có dạng đó.
              assert.ok(!action.options.body.value.includes("$("), where);
              actions.push({ where, set, url: action.options.url.value, body: JSON.parse(action.options.body.value), label: sheet.name });
            }
          }
        }
        for (const feedback of control.feedbacks) {
          id(feedback.id, where);
          assert.deepEqual([feedback.type, feedback.definitionId, feedback.connectionId], ["feedback", "imageFromUrl", connection]);
          option(feedback.options.url, where, "string");
          option(feedback.options.header, where, "string");
          option(feedback.options.interval, where, "number");
          assert.ok(feedback.options.interval.value >= 200);
          const [override] = feedback.styleOverrides;
          assert.deepEqual([override.elementId, override.elementProperty, override.override], [image.id, "base64Image", { value: "png64", isExpression: false }]);
          pictures.push(feedback.options.url.value);
        }
      }
    }
  }
  return { base: instance.config.prefix, actions, pictures };
}

const basic = `Basic ${Buffer.from(`companion:${PIN}`).toString("base64")}`;
/** Như `prepareQuery` của generic-http: ghép địa chỉ gốc, gửi JSON, đăng nhập kiểu Basic. */
const press = (base, { url, body }) =>
  fetch(`${base}${url}`, { method: "POST", headers: { Authorization: basic, "Content-Type": "application/json" }, body: JSON.stringify(body) });

test("file của cả năm mẫu đúng cấu trúc, ghi PIN chỉ khi được yêu cầu", async () => {
  for (const model of Object.keys(MODELS)) {
    const { actions, pictures } = checkConfig(await exportTo(`${model}.companionconfig`, all(model)), model);
    assert.ok(actions.length > 20 && pictures.length > 5, model);
    const ptz = actions.some(({ url }) => url === "/api/ptz/cmd");
    assert.equal(ptz, !["mini", "plus"].includes(model), model);
    // Không có lệnh nào giữ camera quay liên tục (BR-36).
    const held = actions.filter(({ url, body }) => url === "/api/ptz/cmd" && !["nudge", "home", "stop", "preset", "store", "focusauto", "camnext", "camprev"].includes(body.cmd));
    assert.deepEqual(held, [], model);
  }
  const config = await exportTo("co-pin.companionconfig", all("mini"), undefined, PIN);
  assert.equal(Object.values(config.instances)[0].secrets.authPassword, PIN);
  assert.equal(JSON.stringify(config).split(PIN).length, 2, "PIN chỉ nằm ở đúng một chỗ");
  // Bỏ bớt trang thì các phím sang trang vẫn trỏ đúng.
  checkConfig(await exportTo("it-trang.companionconfig", { model: "standard", pages: ["ctrl", "play"], warnSeconds: 5 }), "standard");
});

/** Nút camera nào phải ra gói VISCA nào. Camera đặt tốc độ 60 nên chỉ kiểm hướng. */
const NUDGES = {
  left: /^81 01 06 01 .. .. 01 03 FF$/,
  right: /^81 01 06 01 .. .. 02 03 FF$/,
  up: /^81 01 06 01 .. .. 03 01 FF$/,
  down: /^81 01 06 01 .. .. 03 02 FF$/,
  upleft: /^81 01 06 01 .. .. 01 01 FF$/,
  upright: /^81 01 06 01 .. .. 02 01 FF$/,
  downleft: /^81 01 06 01 .. .. 01 02 FF$/,
  downright: /^81 01 06 01 .. .. 02 02 FF$/,
  zoomin: /^81 01 04 07 2. FF$/,
  zoomout: /^81 01 04 07 3. FF$/,
  focusfar: /^81 01 04 08 2. FF$/,
  focusnear: /^81 01 04 08 3. FF$/,
};
const cameraWants = ({ cmd, value }) => {
  if (cmd === "nudge") return NUDGES[value];
  // Khai báo vị trí 1 của camera là ô nhớ 1.
  if (cmd === "store" || cmd === "preset") return new RegExp(`^81 01 04 3F ${cmd === "store" ? "01" : "02"} 0${value} FF$`);
  return { home: /^81 01 06 04 FF$/, focusauto: /^81 01 04 38 02 FF$/, stop: /^81 01 06 01 .. .. 03 03 FF$/ }[cmd] ?? null;
};
const FUNCTIONS = { StartStopRecording: "StartRecording", StartStopStreaming: "StartStreaming", FadeToBlack: "FadeToBlack", StartStopExternal: "StartExternal", StartStopMultiCorder: "StartMultiCorder", Fullscreen: "FullscreenOn" };
const REPLAY = { stop: "ReplayStopEvents", markin: "ReplayMarkIn", markout: "ReplayMarkOut", live: "ReplayLive", now: "ReplayJumpToNow", playlastout: "ReplayPlayLastEventToOutput", playpause: "ReplayPlayPause" };
/** Lệnh vMix mà một nút phải gửi. */
function vmixWants({ url, body: { cmd, value, step, fn, buttonId } }, plan) {
  const lines = (cue) => cue.items.map(({ function: name, input }) => `${name}&Input=${input.key.replace(KEY, "#")}`);
  if (url === "/api/mixer/fn") return [FUNCTIONS[fn]];
  if (url === "/api/mixer/set") return [step < 0 ? `SetMasterVolume&Value=${100 + step}` : "SetMasterVolume&Value=100"];
  if (url === "/api/replay/cmd") {
    if (cmd === "quick") return [`ReplayACamera${value.camera}`, `ReplayMarkInOutLive&Value=${value.seconds}`, "ReplayPlayLastEventToOutput&Channel=A"];
    if (cmd === "speed") return [`ReplaySetSpeed&Value=${value / 100}`];
    if (cmd === "speedstep") return [`ReplaySetSpeed&Value=${value < 0 ? 0.95 : 1}`];
    if (cmd === "jog") return [`ReplayJumpFrames&Value=${value}`];
    return [REPLAY[cmd]];
  }
  if (url === "/api/fire") {
    const [, kind, id] = /^(ovl|cat):(.+)$/.exec(buttonId) ?? [];
    if (kind === "cat") return [`SelectCategory&Value=${id}`];
    if (kind === "ovl") return [`OverlayInput${id}`];
    // Mỗi dòng thêm được bấm đúng một lần, nên lần nào cũng là bật.
    const extra = plan.overlays.extras.find((o) => `extra:${o.id}` === buttonId);
    if (extra) return [`OverlayInput${extra.channel}In&Input=${extra.input.key.replace(KEY, "#")}`];
    const item = plan.cues.flatMap((cue) => cue.items).find((item) => item.id === buttonId);
    return lines({ items: [item] });
  }
  // Trước mỗi nút, cue 2 đang chạy, trừ GO và PHÁT được bấm lúc đang dừng.
  const cue = { cue: value, prev: 1, next: 3, go: 1, toggle: 1 }[cmd];
  return cue ? lines(plan.cues[cue - 1]) : [];
}

test("gọi thử mọi địa chỉ trong file: đúng kết quả, và ảnh nút nào cũng lấy được", async () => {
  // Replay nhanh chỉ chạy khi đang ghi replay (BR-31).
  await h.call("Function=ReplayStartRecording");
  await until(async () => (await invoke("connection")).vmix.replay.recording, true);
  const seen = new Map();
  let base;
  for (const model of Object.keys(MODELS)) {
    const checked = checkConfig(await exportTo(`${model}.companionconfig`, all(model)), model);
    base = checked.base;
    for (const action of checked.actions) seen.set(`${action.url} ${JSON.stringify(action.body)}`, action);
    for (const url of checked.pictures) seen.set(url, { url });
  }
  assert.equal(base, `http://127.0.0.1:${WEB}`);
  // Camera sẵn sàng thì lệnh PTZ mới có kết quả thật.
  await until(async () => (await invoke("ptz")).cameras[0].state, "ready");
  const { plan } = await invoke("plan");
  const wrong = [];
  for (const [name, action] of seen) {
    if (!action.body) {
      const answer = await fetch(`${base}${action.url}`, { headers: { Authorization: basic } });
      const bytes = Buffer.from(await answer.arrayBuffer());
      const size = [bytes.readUInt32BE(16), bytes.readUInt32BE(20)];
      if (answer.status !== 200 || answer.headers.get("content-type") !== "image/png" || String(size) !== "144,144") wrong.push(`${name}: ${answer.status}`);
      continue;
    }
    // Đang ghi thì phím REPLAY REC là dừng ghi, nên để cuối.
    if (action.body.cmd === "rec") continue;
    const { cmd } = action.body;
    const playing = async () => (await invoke("playback")).state;
    if (action.url === "/api/plan/cmd") {
      await invoke("stop");
      await until(playing, "idle");
      if (cmd !== "go" && cmd !== "toggle") {
        await press(base, { url: action.url, body: { cmd: "cue", value: 2 } });
        await until(async () => (await invoke("playback")).done, 2);
      }
    }
    const camera = action.url === "/api/ptz/cmd";
    const heard = async () => (camera ? (await h.seen("tcp")).map(({ hex }) => hex) : commands());
    const before = (await heard()).length;
    const answer = await press(base, action);
    if (answer.status !== 200) {
      wrong.push(`${name}: ${answer.status} ${await answer.text()}`);
      continue;
    }
    const wants = camera ? [cameraWants(action.body)].filter(Boolean) : vmixWants(action, plan);
    let got = [];
    const missing = () => wants.filter((want) => !got.some((line) => (want instanceof RegExp ? want.test(line) : line.startsWith(want))));
    for (let i = 0; i < 40; i++) {
      got = (await heard()).slice(before);
      if (missing().length === 0) break;
      await page.waitForTimeout(25);
    }
    if (missing().length) wrong.push(`${name}: thiếu ${missing()}, có ${got}`);
    if (camera && cmd === "nudge") await until(async () => (await invoke("ptz")).cameras[0].moving, false);
    if (cmd === "stop" && !camera && action.url === "/api/plan/cmd") await until(playing, "idle");
    // Nút GIỮ đổi cue đang chạy sang chờ GO. Bấm lần nữa để trả lại như cũ.
    if (cmd === "waittoggle") {
      const after = async () => (await invoke("plan")).plan.cues[1].after;
      await until(after, "waitGo");
      await press(base, action);
      await until(after, "continue");
    }

  }
  assert.deepEqual(wrong, []);
  assert.ok(seen.size > 90, `${seen.size} địa chỉ khác nhau`);
  const rec = await press(base, { url: "/api/replay/cmd", body: { cmd: "rec" } });
  assert.equal(rec.status, 200);
  await until(async () => (await commands()).includes("ReplayStopRecording"), true);
  // Đăng nhập sai thì không nút nào chạy.
  const denied = await fetch(`${base}/api/plan/cmd`, { method: "POST", headers: { "Content-Type": "application/json" }, body: '{"cmd":"go"}' });
  assert.equal(denied.status, 401);
});

test("bấm một lần phím quay camera: nhích một nấc rồi tự dừng, dù Companion không báo gì thêm", async () => {
  await press(`http://127.0.0.1:${WEB}`, { url: "/api/ptz/cmd", body: { cmd: "stop" } });
  await until(async () => (await invoke("ptz")).cameras[0].moving, false);
  await page.waitForTimeout(300);
  const before = (await h.seen("tcp")).length;
  assert.equal((await press(`http://127.0.0.1:${WEB}`, { url: "/api/ptz/cmd", body: { cmd: "nudge", value: "left" } })).status, 200);
  await page.waitForTimeout(700);
  const packets = (await h.seen("tcp")).slice(before).filter(({ hex }) => hex.startsWith("81 01 06 01"));
  assert.equal(packets.length, 2, JSON.stringify(packets));
  assert.equal(packets[1].hex, "81 01 06 01 01 01 03 03 FF");
  const turned = packets[1].at - packets[0].at;
  assert.ok(turned >= 200 && turned < 500, `${turned} ms`);
});

test("ảnh nút theo trạng thái thật: GO xanh khi đang chờ, thời gian còn lại đổi đỏ", async () => {
  const pixel = async (name) => {
    const answer = await fetch(`http://127.0.0.1:${WEB}/api/plan/img/${name}`, { headers: { Authorization: basic } });
    const data = Buffer.from(await answer.arrayBuffer()).toString("base64");
    return page.evaluate(async (data) => {
      const img = new Image();
      img.src = `data:image/png;base64,${data}`;
      await img.decode();
      const canvas = Object.assign(document.createElement("canvas"), { width: 144, height: 144 });
      const draw = canvas.getContext("2d");
      draw.drawImage(img, 0, 0);
      return [...draw.getImageData(1, 1, 1, 1).data.slice(0, 3)].join();
    }, data);
  };
  const [plain, red, green] = ["23,27,34", "200,30,30", "21,128,61"];
  await invoke("stop");
  const { plan } = await invoke("plan");
  await invoke("edit_plan", { edit: { type: "updateCue", cue: { ...plan.cues[0], length: 12, after: "waitGo" } } });
  await press(`http://127.0.0.1:${WEB}`, { url: "/api/plan/cmd", body: { cmd: "cue", value: 1 } });
  await until(async () => (await invoke("playback")).state, "running");
  assert.equal(await pixel("remaining.png"), plain);
  await page.waitForTimeout(2600);
  assert.equal(await pixel("remaining.png"), red);
  // Mười giây nữa thì chờ GO.
  for (let i = 0; i < 60 && (await invoke("playback")).state !== "holding"; i++) await page.waitForTimeout(200);
  assert.deepEqual([await pixel("go.png"), await pixel("remaining.png")], [green, red]);
  await invoke("stop");
  // Nhật ký biết nút nào do Companion bấm (FR-80).
  const [file] = readdirSync(join(h.folder, "logs"));
  const rows = readFileSync(join(h.folder, "logs", file), "utf8").trim().split("\n").map((line) => JSON.parse(line));
  assert.ok(rows.some((row) => row.function === "SelectCategory" && row.source === "companion"));
});
