// Phiếu thử phần A và B với vMix THẬT đang mở trên máy này: node tests/real-vmix.mjs [B6,B7]
// Diễn tập dài (phần C), mặc định 60 phút: node tests/real-vmix.mjs C1 60
// Không nằm trong `npm run test:desktop`. Chỉ chạy trên show thử: thấy input lạ thì dừng ngay.
// App nối qua một cầu trong máy, để giả được cảnh rút mạng mà không đụng tới mạng thật.
import assert from "node:assert/strict";
import { connect, createServer } from "node:net";
import { harness } from "./app.mjs";
import { closeWindow, windows } from "./win.mjs";

const KNOWN = /^(clip-[AB]\.mp4|List.*|logo\.png|nen\.png|Colour|Scoreboard 1- VBA\.gtzip|AnimatedHD\.xaml|Replay.*)$/;
const [HTTP, PUSH] = [24088, 24099];
const wait = (ms) => new Promise((done) => setTimeout(done, ms));
const xml = async () => (await fetch("http://127.0.0.1:8088/api/")).text();
const call = async (Function, args = {}) => {
  const query = new URLSearchParams({ Function, ...args }).toString().replaceAll("+", "%20");
  const response = await fetch(`http://127.0.0.1:8088/api/?${query}`);
  assert.equal(response.status, 200, Function);
};
const read = (text) => {
  const list = [...text.matchAll(/<input ([^>]*)>/g)].map((m) => Object.fromEntries([...m[1].matchAll(/(\w+)="([^"]*)"/g)].map((a) => [a[1], a[2]])));
  const tag = (name) => text.match(new RegExp(`<${name}[^>]*>([^<]*)</${name}>`))?.[1];
  const overlays = Object.fromEntries([...text.matchAll(/<overlay number="(\d+)">(\d+)</g)].map((m) => [m[1], Number(m[2])]));
  return { list, program: Number(tag("active")), preview: Number(tag("preview")), recording: tag("recording") === "True", ftb: tag("fadeToBlack") === "True", overlays, text };
};
const now = async () => read(await xml());
async function until(what, test, limit = 4000) {
  const start = performance.now();
  for (;;) {
    if (await test()) return Math.round(performance.now() - start);
    assert.ok(performance.now() - start < limit, `quá ${limit} ms: ${what}`);
    await wait(10);
  }
}

const first = await now();
for (const { title } of first.list) assert.match(title, KNOWN, `show có input lạ "${title}", không thử trên show này`);
const id = Object.fromEntries(first.list.map((input) => [input.title.replace(/ - .*/, "").replace(/\..*/, ""), input]));
const { "clip-A": A, "clip-B": B, List, logo, nen, "Scoreboard 1- VBA": score } = id;
assert.ok(A && B && List && logo && nen && score, "thiếu input mẫu");

// Cầu nối: mở thì chuyển nguyên văn, đóng thì cắt mọi kết nối như rút mạng.
let open = true;
const live = new Set();
let passed = [];
const bridge = (from, to) =>
  createServer((socket) => {
    if (!open) return socket.destroy();
    const out = connect(to, "127.0.0.1");
    for (const end of [socket, out]) {
      live.add(end);
      end.on("error", () => {}).on("close", () => (live.delete(end), socket.destroy(), out.destroy()));
    }
    if (to === 8088) socket.on("data", (data) => { const line = /GET \/api\/\?(Function=\S+)/i.exec(String(data))?.[1]; if (line) passed.push({ at: performance.now(), line: decodeURIComponent(line.replaceAll("+", " ")) }); });
    socket.pipe(out).pipe(socket);
  }).listen(from, "127.0.0.1");
const servers = [bridge(HTTP, 8088), bridge(PUSH, 8099)];
const sent = () => passed.map((entry) => entry.line).filter((line) => !line.includes("SnapshotInput"));
const clear = () => (passed = []);

const h = harness({ http: HTTP, cdp: 24133, push: PUSH });
const results = [];
let page;
const only = process.argv[2]?.split(",");
const step = async (id, name, run) => {
  if (only ? !["B2", ...only].includes(id) : id === "C1") return;
  try {
    results.push([id, "đạt", name, (await run()) ?? ""]);
  } catch (error) {
    results.push([id, "HỎNG", name, String(error.message).split("\n").slice(0, 4).join(" ").slice(0, 300)]);
  }
  console.log(results.at(-1).join(" | "));
};
const invoke = (command, args) => page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
/** Lý do lõi từ chối. */
const refused = (item) => page.evaluate((item) => window.__TAURI_INTERNALS__.invoke("run_command", { item }).then(() => "đã gửi", (error) => JSON.stringify(error)), item);
const ref = (input) => ({ key: input.key, number: Number(input.number), title: input.title, kind: input.type });
const command = (name, input, params = {}, holdMs = null) => ({ id: "", label: "", type: "vmix", function: name, input: input && ref(input), params, holdMs, asText: false, noFade: false, noBus: false });
const run = (item) => invoke("run_command", { item });
const cue = (name, length, after, items, overlays = []) => ({ id: "", name, length, after, items, overlays });
async function plan(cues) {
  await invoke("stop");
  await invoke("create_plan", { name: "Phiếu thử", date: "2026-12-30" });
  for (const [at, cue] of cues.entries()) await invoke("edit_plan", { edit: { type: "insertCue", at, cue } });
}
const state = async () => (await invoke("playback")).state;
const seen = async () => (await invoke("connection")).vmix;

try {
  await h.startApp();
  page = h.page;
  await page.setViewportSize({ width: 1600, height: 900 });
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await page.getByRole("button", { name: "Kết nối", exact: true }).click();
  await page.locator('.chip[data-phase="connected"]').waitFor();

  await step("A1", "đúng phiên bản, số input, tên và loại", async () => {
    const [vmix, real] = [await seen(), await now()];
    assert.deepEqual(vmix.inputs.map((i) => [i.key, i.number, i.title, i.kind]), real.list.map((i) => [i.key, Number(i.number), i.title, i.type]));
    assert.equal(vmix.simulated, false);
    return `${vmix.version} ${vmix.edition}, ${vmix.inputs.length} input`;
  });
  await step("A2", "cắt trong vMix, tally trong app đổi theo", async () => {
    await until("tally tức thời", async () => (await invoke("connection")).liveTally);
    const times = [];
    for (const input of [B, nen, A]) {
      await call("CutDirect", { Input: input.key });
      times.push(await until("tally", async () => (await seen()).inputs.find((i) => i.key === input.key).tally === "program"));
      await wait(200);
    }
    return `${times.join(", ")} ms`;
  });
  await step("B1", "chưa cho phép thì không gửi gì", async () => {
    clear();
    assert.match(await refused(command("CutDirect", B)), /locked/);
    assert.deepEqual(sent(), []);
    assert.equal((await now()).program, Number(A.number));
  });
  await step("B2", "cho phép máy này, vMix không đổi gì", async () => {
    await page.getByRole("button", { name: "Cài đặt", exact: true }).click();
    const dialog = () => page.locator("dialog[open]").last();
    await dialog().getByRole("tab", { name: "vMix", exact: true }).click();
    await dialog().getByRole("button", { name: /^Cho phép/ }).first().click();
    await dialog().getByRole("button", { name: /Cho phép gửi lệnh tới/ }).click();
    await page.getByText("Gửi lệnh tới vMix thật").first().waitFor();
    await wait(600);
    assert.deepEqual(sent(), []);
  });
  while (await page.locator("dialog[open]").count()) await page.keyboard.press("Escape");
  await step("B3", "Cut, Fade, đưa lên Preview", async () => {
    const times = [];
    for (const [name, input, params] of [["PreviewInput", B, {}], ["Cut", nen, {}], ["Fade", B, { Duration: "500" }]]) {
      const start = performance.now();
      await run(command(name, input, params));
      times.push(`${name} ${Math.round(performance.now() - start)} ms`);
      await until(name, async () => (await now())[name === "PreviewInput" ? "preview" : "program"] === Number(input.number));
      await wait(200);
    }
    return times.join(", ");
  });
  await step("B4", "đổi thứ tự input, nút cũ vẫn đúng input", async () => {
    await call("MoveInput", { Input: B.key, Value: "1" });
    await wait(1200);
    const moved = (await now()).list.find((i) => i.key === B.key).number;
    await run(command("CutDirect", A));
    await run(command("CutDirect", B));
    await until("cắt", async () => { const v = await now(); return v.list[v.program - 1].key === B.key; });
    await call("MoveInput", { Input: B.key, Value: B.number });
    await wait(1200);
    assert.equal((await now()).list.find((i) => i.key === B.key).number, B.number);
    return `input ${B.number} dời tới ${moved}`;
  });
  await step("B5", "khóa lại thì không gửi", async () => {
    await invoke("lock_vmix");
    clear();
    assert.match(await refused(command("CutDirect", A)), /locked/);
    assert.deepEqual(sent(), []);
    await invoke("allow_vmix", { vmix: { host: "127.0.0.1", port: HTTP, version: 30 } });
  });
  await step("B6", "kế hoạch 5 cue, Chờ GO và Lặp đến khi GO", async () => {
    await plan([
      // Clip không đặt *Giữ trong* thì cue kéo dài theo clip (BR-13).
      cue("1", 2, "continue", [command("CutDirect", A, {}, 300)]),
      cue("2", 1, "waitGo", [command("CutDirect", B, {}, 300)]),
      cue("3", 2, "loopUntilGo", [command("CutDirect", nen)]),
      cue("4", 2, "continue", [command("CutDirect", logo)]),
      cue("5", 1, "continue", [command("Fade", A, { Duration: "300" }, 300)]),
    ]);
    clear();
    await invoke("play", { from: null });
    await until("Chờ GO", async () => (await state()) === "holding", 6000);
    await invoke("go", { held: null, from: null });
    await wait(2600);
    assert.equal(await state(), "looping");
    await invoke("go", { held: null, from: null });
    await until("hết", async () => (await state()) === "idle", 9000);
    const lines = passed.filter(({ line }) => /CutDirect|Fade/.test(line));
    const order = lines.map(({ line }) => [A, B, nen, logo].findIndex((i) => line.includes(i.key)));
    assert.deepEqual(order.filter((n, i) => n !== order[i - 1]), [0, 1, 2, 3, 0], `thứ tự ${order}`);
    return `cue 1 dài ${Math.round(lines[1].at - lines[0].at)} ms (đặt 2000)`;
  });
  const overlays = async (channels) => {
    const { plan: open } = await invoke("plan");
    await invoke("edit_plan", { edit: { type: "setOverlays", overlays: { ...open.overlays, auto: true, channels } } });
  };
  await step("B7", "overlay luôn bật, nhảy qua lại vài cue, logo không nháy", async () => {
    await plan([1, 2, 3].map((n) => cue(String(n), 30, "continue", [command("CutDirect", [A, B, nen][n - 1])])));
    await overlays([{ channel: 1, active: true, mode: "always", input: ref(logo) }]);
    clear();
    await invoke("play", { from: null });
    await until("logo lên", async () => (await now()).overlays[1] === Number(logo.number));
    const { plan: open } = await invoke("plan");
    for (const at of [2, 0, 1]) {
      await invoke("play", { from: open.cues[at].id });
      for (let i = 0; i < 15; i++) { assert.equal((await now()).overlays[1], Number(logo.number), "logo mất"); await wait(30); }
    }
    const count = sent().filter((line) => line.includes("OverlayInput")).length;
    await invoke("stop");
    await until("logo xuống", async () => !(await now()).overlays[1]);
    return `${count} lệnh overlay cho 4 lần đổi cue`;
  });
  await step("B8", "overlay nhường cue, cue thay bảng tên cùng kênh", async () => {
    await plan([cue("1", 30, "continue", [command("CutDirect", A)]), cue("2", 30, "continue", [command("CutDirect", B)], [{ channel: 1, input: ref(score) }]), cue("3", 30, "continue", [command("CutDirect", nen)])]);
    await overlays([{ channel: 1, active: true, mode: "yieldToCue", input: ref(logo) }]);
    const { plan: open } = await invoke("plan");
    await invoke("play", { from: null });
    await until("logo", async () => (await now()).overlays[1] === Number(logo.number));
    const watch = async (from, wanted) => {
      let gap = 0;
      await invoke("play", { from });
      const start = performance.now();
      while (performance.now() - start < 2500) { const shown = (await now()).overlays[1]; if (shown === wanted) return `${Math.round(performance.now() - start)} ms, trống ${gap} lần đọc`; if (!shown) gap++; await wait(15); }
      throw new Error(`overlay không thành ${wanted}, đang ${(await now()).overlays[1]}`);
    };
    const there = await watch(open.cues[1].id, Number(score.number));
    await wait(1500);
    const back = await watch(open.cues[2].id, Number(logo.number));
    await invoke("stop");
    await wait(1500);
    return `sang bảng tên ${there}; trả lại logo ${back}`;
  });
  await step("B9", "fader trong app trùng vMix", async () => {
    const got = [];
    for (const level of [25, 50, 75, 100]) {
      await invoke("set_level", { strip: { type: "input", key: A.key }, level });
      await until(`mức ${level}`, async () => Math.abs(Number((await now()).list.find((i) => i.key === A.key).volume) - (level / 100) ** 4 * 100) < 0.01);
      await until(`app thấy ${level}`, async () => (await seen()).inputs.find((i) => i.key === A.key).volume === level);
      got.push(level);
    }
    return got.join(", ");
  });
  await step("B10", "kéo fader khi vMix đang fade, tay thắng", async () => {
    const volume = async () => Number((await now()).list.find((i) => i.key === B.key).volume);
    await call("CutDirect", { Input: nen.key });
    await plan([cue("1", 30, "continue", [command("CutDirect", B, {}, 300)])]);
    const { plan: made } = await invoke("plan");
    await invoke("edit_plan", { edit: { type: "setInfo", name: made.name, info: { ...made.info, fade: { on: true, ms: 3000, level: 100 } } } });
    await invoke("play", { from: null });
    await until("đang fade", async () => (await now()).list[(await now()).program - 1].key === B.key);
    await wait(900);
    const middle = await volume();
    assert.ok(middle < 90, `không thấy fade, đang ${middle}`);
    await invoke("set_level", { strip: { type: "input", key: B.key }, level: 50 });
    await wait(4500);
    const settled = await volume();
    await wait(1500);
    assert.deepEqual([settled, await volume()], [6.25, 6.25]);
    await invoke("stop");
    await invoke("set_level", { strip: { type: "input", key: B.key }, level: 100 });
    return `giữa fade ${middle.toFixed(1)}, sau cùng đúng mức tay kéo 50`;
  });
  await step("B11", "quét Video List, trả về mục cũ, không tự phát", async () => {
    await call("CutDirect", { Input: A.key });
    await wait(500);
    const before = (await now()).list.find((i) => i.key === List.key);
    const result = await invoke("scan_list", { key: List.key, from: 1, to: 3 });
    await wait(600);
    const after = (await now()).list.find((i) => i.key === List.key);
    assert.deepEqual([result.read, result.missing], [3, []]);
    assert.equal(after.selectedIndex, before.selectedIndex);
    assert.equal(after.state, "Paused");
    return (await seen()).inputs.find((i) => i.key === List.key).items.map((i) => `${i.name} ${i.durationMs}`).join(", ");
  });
  await step("B12", "REC: bấm hai lần để ghi, rồi dừng", async () => {
    if (!(await page.locator(".switch").count())) await page.getByRole("button", { name: "Mixer", exact: true }).click();
    const rec = page.locator(".switch", { hasText: "REC" }).first();
    const press = async () => { await rec.click(); await wait(600); await rec.click(); };
    await press();
    const on = await until("ghi", async () => (await now()).recording, 6000);
    await wait(1500);
    assert.equal(await rec.getAttribute("data-on"), "true");
    await press();
    const off = await until("dừng ghi", async () => !(await now()).recording, 6000);
    return `bật ${on} ms, tắt ${off} ms`;
  });
  await step("B13", "đổi nguồn Output 2, External 2 và Mix", async () => {
    const output = async () => (await now()).text.match(/<output type="output" number="2" ([^/]*)\/>/)[1].trim();
    const got = [];
    for (const [name, source, wanted] of [["output2", { type: "input", key: logo.key }, `inputNumber="${logo.number}"`], ["output2", { type: "mix", mix: 2 }, 'mix="2"'], ["external2", { type: "multiView" }, "MultiView"], ["output2", { type: "program" }, 'source="Output"']]) {
      await invoke("set_output", { output: name, source });
      await until(name, async () => (await output()).includes(wanted));
      got.push(`${name} → ${await output()}`);
    }
    return got.join("; ");
  });
  await step("B15", "tỷ số vào title, chỉ gửi trường vừa đổi", async () => {
    await invoke("score_edit", { edit: { type: "sport", sport: "volleyball" } });
    await invoke("score_edit", { edit: { type: "team", side: "home", name: "Sông Lam", code: "SLA", color: null } });
    await invoke("title_edit", { edit: { type: "add", input: ref(score) } });
    const title = (await invoke("titles")).titles.at(-1).target;
    for (const [field, name] of [["homeName", "Home Title.Text"], ["homeScore", "Home Score.Text"], ["awayScore", "Away Score.Text"]]) await invoke("title_edit", { edit: { type: "map", id: title.id, field, name } });
    await invoke("title_edit", { edit: { type: "on", id: title.id, on: true } });
    const field = async (name) => (await xml()).match(new RegExp(`name="${name}">([^<]*)`))[1];
    await until("tên đội", async () => (await field("Home Title.Text")) === "Sông Lam");
    await wait(500);
    clear();
    await invoke("score_order", { order: { cmd: "add", side: "home", value: 1 } });
    await until("điểm", async () => (await field("Home Score.Text")) === "1");
    await wait(400);
    const lines = sent();
    assert.equal(lines.length, 1, lines.join("; "));
    await invoke("title_edit", { edit: { type: "remove", id: title.id } });
    return lines[0].replace(score.key, "#");
  });
  await step("B16", "rút mạng 12 giây khi đang phát, không gửi bù lệnh cũ", async () => {
    await plan([cue("1", 3, "continue", [command("CutDirect", A, {}, 300)]), cue("2", 4, "continue", [command("CutDirect", B, {}, 300)]), cue("3", 60, "continue", [command("CutDirect", nen)])]);
    await overlays([]);
    await invoke("play", { from: null });
    await until("cue 1", async () => (await now()).list[(await now()).program - 1].key === A.key);
    open = false;
    for (const end of live) end.destroy();
    clear();
    await wait(12000);
    const cue3 = (await invoke("plan")).plan.cues[2].id;
    assert.equal((await invoke("playback")).cue, cue3, "đồng hồ không chạy tiếp");
    open = true;
    const back = await until("nối lại", async () => (await invoke("connection")).phase === "connected", 15000);
    await wait(2500);
    const late = sent().filter((line) => line.includes("CutDirect"));
    assert.deepEqual(late, [], "gửi bù");
    assert.equal((await now()).program, Number(A.number), "vMix bị đổi hình");
    await invoke("stop");
    return `nối lại sau ${back} ms`;
  });
  /** Các lần đọc liên tiếp tới khi kênh hiện đúng input. Đếm lần đọc thấy kênh trống. */
  const swap = async (channel, wanted, act) => {
    const start = performance.now();
    await act();
    for (let empty = 0; performance.now() - start < 3000; await wait(15)) {
      const shown = (await now()).overlays[channel];
      if (shown === wanted) return `${Math.round(performance.now() - start)} ms, trống ${empty} lần đọc`;
      if (!shown) empty++;
    }
    throw new Error(`kênh ${channel} không thành ${wanted}, đang ${(await now()).overlays[channel]}`);
  };
  await step("B19", "GO sớm khi cue Chờ GO còn đang chạy, bấm đúp chỉ đi một cue", async () => {
    await plan([
      cue("1", 60, "waitGo", [command("CutDirect", A, {}, 5000), command("CutDirect", logo)]),
      cue("2", 60, "waitGo", [command("CutDirect", nen)]),
      cue("3", 60, "continue", [command("CutDirect", B)]),
      cue("4", 1, "waitGo", [command("CutDirect", A)]),
    ]);
    const ids = (await invoke("plan")).plan.cues.map((cue) => cue.id);
    await page.locator("li .cue").first().locator(".cue-time").click();
    clear();
    await page.keyboard.press("g");
    await until("cue 1", async () => (await now()).program === Number(A.number));
    await wait(1000);
    const start = performance.now();
    await page.locator(".go").dblclick();
    await until("cue 2", async () => (await now()).program === Number(nen.number));
    const took = Math.round(performance.now() - start);
    await wait(6000);
    assert.equal((await invoke("playback")).cue, ids[1], "bấm đúp nhảy hai cue");
    assert.deepEqual(sent().filter((line) => line.includes(logo.key)), [], "lệnh của cue đã bỏ vẫn chạy");
    await page.keyboard.press("g");
    await until("cue 3", async () => (await now()).program === Number(B.number));
    // Cue tự động tiếp tục: GO không làm gì.
    await wait(500);
    await page.keyboard.press("g");
    await wait(800);
    assert.equal((await invoke("playback")).cue, ids[2]);
    await invoke("stop");
    return `GO tới lúc vMix đổi hình ${took} ms, tính cả bấm đúp`;
  });
  await step("B20", "sửa cue trên bảng khi đang phát, vMix không nhận lệnh lạ", async () => {
    await plan([cue("1", 60, "waitGo", [command("CutDirect", A)]), cue("2", 60, "waitGo", [command("CutDirect", nen)])]);
    await invoke("play", { from: null });
    await until("cue 1", async () => (await now()).program === Number(A.number));
    clear();
    const row = page.locator("li .cue").nth(1);
    await row.locator(".cue-time").click();
    await row.locator(".cue-length").click();
    await page.keyboard.type("2:30");
    await page.keyboard.press("Tab");
    await page.keyboard.type("gpw 123 c");
    await page.keyboard.press("Enter");
    await until("lưu", async () => { const { name, length } = (await invoke("plan")).plan.cues[1]; return name === "gpw 123 c" && length === 150; });
    await wait(500);
    assert.deepEqual(sent(), []);
    assert.equal(await state(), "running");
    await invoke("stop");
  });
  await step("B21", "overlay thêm: gõ tìm input, hai dòng chung kênh thay nhau, Dừng không tắt", async () => {
    await plan([cue("1", 60, "waitGo", [command("CutDirect", A)])]);
    await overlays([{ channel: 1, active: true, mode: "always", input: ref(logo) }]);
    await page.getByTitle(/^Overlay chương trình/).click();
    const panel = page.locator(".overlay-panel:popover-open");
    const found = page.locator(".input-combo-list:popover-open [aria-selected=true]");
    await panel.getByRole("button", { name: "Thêm overlay", exact: true }).focus();
    clear();
    for (const text of ["scoreboard", "nen"]) { await page.keyboard.type(text); await found.waitFor(); await page.keyboard.press("Enter"); await wait(200); }
    const { extras } = (await invoke("plan")).plan.overlays;
    assert.deepEqual(extras.map((extra) => extra.input.key), [score.key, nen.key]);
    assert.deepEqual(sent(), [], "gõ để tìm mà vMix nhận lệnh");
    const { channel } = extras[0];
    const button = (index) => panel.locator(".extras > ul > li").nth(index).locator(".manual");
    const got = [await swap(channel, Number(score.number), () => button(0).click())];
    await wait(1200);
    got.push(await swap(channel, Number(nen.number), () => button(1).click()));
    await wait(1200);
    await page.keyboard.press("Escape");
    // Phát rồi dừng: logo của chương trình tắt, dòng thêm vẫn còn.
    await invoke("play", { from: null });
    await until("logo", async () => (await now()).overlays[1] === Number(logo.number));
    await invoke("stop");
    await until("logo tắt", async () => !(await now()).overlays[1]);
    assert.equal((await now()).overlays[channel], Number(nen.number));
    await invoke("show_overlay", { channel, input: null });
    await until("tắt tay", async () => !(await now()).overlays[channel]);
    return `kênh ${channel}: bật ${got[0]}; thay ${got[1]}`;
  });
  await step("B22", "overlay thêm và GO sớm qua HTTP API, như máy tính bảng và Companion", async () => {
    await plan([cue("1", 60, "waitGo", [command("CutDirect", A)]), cue("2", 60, "waitGo", [command("CutDirect", B)])]);
    const { plan: open } = await invoke("plan");
    await invoke("edit_plan", { edit: { type: "setOverlays", overlays: { ...open.overlays, extras: [score, logo].map((input) => ({ channel: 3, input: ref(input) })) } } });
    const [first, second] = (await invoke("plan")).plan.overlays.extras.map((extra) => extra.id);
    await invoke("set_web_pin", { pin: "4826" });
    await invoke("set_web", { settings: { enabled: true, lan: false, port: 24190 } });
    const post = async (path, body) => {
      const response = await fetch(`http://127.0.0.1:24190${path}`, { method: "POST", headers: { "X-DP-Pin": "4826", "Content-Type": "application/json" }, body: JSON.stringify(body) });
      assert.equal(response.status, 200, await response.text());
    };
    const fire = (id) => () => post("/api/fire", { buttonId: `extra:${id}` });
    const got = [await swap(3, Number(score.number), fire(first))];
    await wait(1200);
    got.push(await swap(3, Number(logo.number), fire(second)));
    await wait(1200);
    await fire(second)();
    await until("tắt", async () => !(await now()).overlays[3]);
    await post("/api/plan/cmd", { cmd: "go" });
    await until("cue 1", async () => (await now()).program === Number(A.number));
    await wait(500);
    const held = (await invoke("playback")).cue;
    await Promise.all([1, 2].map(() => post("/api/plan/cmd", { cmd: "go", held })));
    await until("cue 2", async () => (await now()).program === Number(B.number));
    await wait(500);
    assert.equal(await state(), "running", "hai máy cùng bấm mà đi quá một cue");
    await invoke("stop");
    await invoke("set_web", { settings: { enabled: false, lan: false, port: 24190 } });
    return `bật ${got[0]}; thay ${got[1]}`;
  });
  await step("C1", "diễn tập dài: đủ loại cue, một lần rút mạng, một lần đóng cửa sổ", async () => {
    const minutes = Number(process.argv[3] ?? 60);
    await invoke("set_awake", { on: true });
    const EACH = minutes < 10 ? 8 : 20;
    const count = Math.max(6, Math.round((minutes * 60) / EACH));
    const shots = [A, nen, B, logo];
    const cues = Array.from({ length: count }, (_, n) => {
      const items = [command(n % 3 === 1 ? "Fade" : "CutDirect", shots[n % 4], n % 3 === 1 ? { Duration: "300" } : {}, 300)];
      if (n % 5 === 2) items.push(command("SelectIndex", List, { Value: String((n % 3) + 1) }, 200));
      if (n % 5 === 3) items.push(command("SetText", score, { SelectedName: "Home Score.Text", Value: String(n) }));
      const overlay = n % 4 === 2 ? [{ channel: 1, input: ref(score) }] : [];
      const after = n % 15 === 9 ? "waitGo" : n % 15 === 13 ? "loopUntilGo" : "continue";
      return cue(`Cue ${n + 1}`, EACH, after, items, overlay);
    });
    await plan(cues);
    await overlays([{ channel: 1, active: true, mode: "yieldToCue", input: ref(logo) }, { channel: 2, active: true, mode: "always", input: ref(nen) }]);
    const order = (await invoke("plan")).plan.cues.map((cue) => cue.id);
    clear();
    // Theo dõi từ ngoài trang, để đóng cửa sổ vẫn đo được: lệnh cắt hình của từng cue tới vMix lúc nào.
    const began = performance.now();
    await invoke("play", { from: null });
    const [cutAt, closeAt] = [began + minutes * 60e3 * 0.35, began + minutes * 60e3 * 0.6];
    let [cut, closed, gos, last] = [null, false, 0, -1];
    const starts = [];
    const jumps = [];
    for (;;) {
      const view = await invoke("playback");
      if (view.state === "idle") break;
      const at = order.indexOf(view.cue);
      if (at !== last) {
        if (at !== last + 1) jumps.push(`${last + 1}→${at + 1}`);
        starts[at] = { at: performance.now(), free: last < 0 || cues[last].after === "continue" };
        last = at;
      }
      if (view.state === "holding" || (view.state === "looping" && performance.now() - starts[at].at > (EACH + 3) * 1000)) {
        await wait(1000);
        await invoke("go", { held: view.state === "holding" ? view.cue : null, from: null });
        gos++;
        await wait(400);
      }
      if (cut === null && performance.now() > cutAt) {
        open = false;
        for (const end of live) end.destroy();
        cut = performance.now();
      } else if (cut > 0 && !open && performance.now() - cut > 15000) open = true;
      if (!closed && open && performance.now() > closeAt) {
        closed = true;
        await closeWindow(h.app.pid);
        await until("ô trạng thái nhỏ", async () => (await windows(h.app.pid)).some((w) => w.visible && w.title !== "RecMedia Director" && /Đang|CHỜ|chờ/.test(w.title)), 8000);
        await wait(5000);
        await invoke("open_main");
      }
      assert.ok(performance.now() - began < minutes * 60e3 * 1.4 + 90e3, "quá lâu, có thể treo");
      await wait(20);
    }
    assert.deepEqual(jumps, [], "nhảy cue");
    assert.equal(last, count - 1, "không tới cue cuối");
    // Lệnh cắt hình tới vMix đúng thứ tự. Chỉ được thiếu những cue rơi vào lúc rút mạng.
    const cuts = passed.filter(({ line }) => /Function=(CutDirect|Fade)&/.test(line));
    const seenAt = [];
    let from = 0;
    for (let n = 0; n < count; n++) {
      const next = cuts.findIndex((entry, i) => i >= from && entry.line.includes(shots[n % 4].key));
      const expected = starts[n].at;
      if (next >= 0 && Math.abs(cuts[next].at - expected) < 1000) { seenAt[n] = cuts[next].at; from = next + 1; while (from < cuts.length && cues[n].after === "loopUntilGo" && cuts[from].line === cuts[next].line) from++; }
    }
    const lost = cues.map((_, n) => n).filter((n) => seenAt[n] === undefined);
    assert.ok(lost.length <= Math.ceil(26 / EACH) + 1, `thiếu lệnh của cue ${lost.map((n) => n + 1)}`);
    for (const n of lost) assert.ok(starts[n].at >= cut - 1000 && starts[n].at <= cut + 27000, `cue ${n + 1} mất lệnh ngoài lúc rút mạng`);
    // Lệch so với lịch, cộng dồn trong từng đoạn tự chạy.
    let [anchor, worst] = [null, 0];
    for (let n = 0; n < count; n++) {
      if (seenAt[n] === undefined) continue;
      if (anchor === null || !starts.slice(anchor + 1, n + 1).every((start) => start.free)) { anchor = n; continue; }
      worst = Math.max(worst, Math.abs(seenAt[n] - seenAt[anchor] - (n - anchor) * EACH * 1000));
    }
    assert.ok(worst < 100, `lệch ${worst.toFixed(0)} ms`);
    const problems = Object.values((await invoke("playback")).problems);
    await until("overlay của chương trình tắt khi hết", async () => { const { overlays: left } = await now(); return !left[1] && !left[2]; });
    return `${((performance.now() - began) / 60e3).toFixed(1)} phút, ${count} cue, ${gos} lần GO, lệch lớn nhất ${worst.toFixed(0)} ms, ${lost.length} cue không gửi vì rút mạng, ${passed.length} lệnh, báo lỗi còn lại ${problems.length}`;
  });
} finally {
  open = true;
  await call("CutDirect", { Input: A.key }).catch(() => {});
  await call("OverlayInputAllOff").catch(() => {});
  await h.stopAll();
  for (const end of live) end.destroy();
  for (const server of servers) server.close();
}
const bad = results.filter(([, result]) => result !== "đạt").length;
console.log(`\n${results.length - bad} đạt, ${bad} hỏng`);
process.exit(bad ? 1 : 0);
