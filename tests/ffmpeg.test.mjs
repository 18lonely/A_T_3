// Tự bám qua RTSP và SRT với ffmpeg thật và hình H.264, camera ảo khép kín trên 127.0.0.1. Không nằm
// trong `npm run test:desktop` vì dự án không kèm ffmpeg. Chạy riêng, cần build trước:
//   $env:FFMPEG = "C:\đường\dẫn\ffmpeg.exe"; node --test tests/ffmpeg.test.mjs
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";
import { rtsp, srt } from "./video-source.mjs";

const ffmpeg = process.env.FFMPEG;
const HTTP = 20288;
const PUSH = 20289;
const h = harness({ http: HTTP, cdp: 21533, push: PUSH, env: { RECMEDIA_DIRECTOR_FFMPEG: ffmpeg } });
const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));
const invoke = (command, args) =>
  h.page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const track = async () => (await invoke("ptz")).cameras[0].track;
const camera = async () => (await h.cameras()).tcp;
const turn = (on) => invoke("ptz_command", { camera: "a", command: { cmd: "track", value: on } });
/** ffmpeg do app mở: con của app. */
const children = () =>
  execFileSync("powershell", ["-NoProfile", "-Command", `(Get-CimInstance Win32_Process -Filter "ParentProcessId=${h.app.pid} and Name='ffmpeg.exe'").ProcessId`], { encoding: "utf8" })
    .split(/\s+/)
    .filter(Boolean);

async function eventually(check, what, seconds = 15) {
  const begin = Date.now();
  while (!(await check())) {
    assert.ok(Date.now() - begin < seconds * 1000, `không thấy: ${what}, ${JSON.stringify(await track())}`);
    await wait(25);
  }
  return Date.now() - begin;
}

/** Quay phim màn hình của camera ảo: lấy từng ảnh và đưa vào bộ nén theo đúng nhịp. */
function film(source, fps) {
  const own = { frozen: false, on: true, shots: 0, since: performance.now() };
  let last = null;
  let next = performance.now();
  (async () => {
    while (own.on) {
      next += 1000 / fps;
      if (!own.frozen || !last) last = Buffer.from(await (await fetch(`http://127.0.0.1:${h.ports.web}/_picture/tcp.jpg`)).arrayBuffer());
      if (!own.on) return;
      source.shot?.();
      own.shots++;
      source.child.stdin.write(last);
      await wait(Math.max(0, next - performance.now()));
    }
  })().catch(() => {});
  return own;
}

let port = 20310;
async function open(kind, fps, more = "") {
  port++;
  const input = ["-f", "image2pipe", "-c:v", "mjpeg", "-framerate", String(fps)];
  const source = kind === "rtsp" ? await rtsp(ffmpeg, port, input, fps) : srt(ffmpeg, port, input, fps, more);
  const reel = film(source, fps);
  const tail = kind === "rtsp" ? "/luong" : "?latency=900000&streamid=a";
  const setup = {
    cameras: [
      {
        id: "a",
        name: "a",
        link: { type: "visca", wire: "tcp", host: "127.0.0.1", port: h.ports.tcp, address: 1, firstPreset: 0 },
        speed: 100,
        presets: [],
        light: "off",
        tallyInput: null,
        green: false,
        track: { picture: `${kind}://127.0.0.1:${port}${tail}`, onAir: "gentle", lost: "stay", lostPreset: 1 },
      },
    ],
  };
  await invoke("set_ptz_setup", { setup });
  await wait(700);
  const close = async () => {
    reel.on = false;
    source.close();
    // App có thể đã bị tắt ngang.
    await turn(false).catch(() => {});
    await wait(200);
  };
  return { source, reel, close };
}

before(async () => {
  if (!ffmpeg) return;
  await h.startDevices(20300);
  await h.startSim("--push-port", PUSH);
  await h.startApp();
  await invoke("connect", { host: `127.0.0.1:${HTTP}`, port: HTTP });
});
after(() => ffmpeg && h.stopAll());

/**
 * Mất hình lúc camera đã quay liền `turned` mili giây: bao lâu sau thì camera đứng hẳn. Vừa bắt đầu quay
 * thì hình chưa kịp nhúc nhích, nên hình đứng đúng lúc đó phải lâu hơn mới nhận ra.
 */
async function stall(cut, turned = 500) {
  await eventually(async () => (await track()).state === "following" && (await camera()).moving, "đang quay theo");
  let from = performance.now();
  await eventually(async () => {
    if (!(await camera()).moving) from = performance.now();
    return performance.now() - from >= turned;
  }, "đang quay");
  cut();
  const begin = performance.now();
  let stopped = 0;
  while (performance.now() - begin < 1800) {
    if ((await camera()).moving) stopped = performance.now() - begin;
    // Hỏi dồn dập thì bộ giả lập vẽ hình không kịp.
    await wait(4);
  }
  return Math.round(stopped);
}

for (const [kind, fps, more] of [
  ["rtsp", 25],
  ["srt", 25],
  ["rtsp", 50],
  ["srt", 50],
  ["srt", 25, "&latency=60000"],
]) {
  test(`${kind} ${fps} hình/giây ${more ?? ""}: vào giữa, giữ khi đi lại, mất hình thì dừng`, { skip: !ffmpeg, timeout: 90_000 }, async (t) => {
    const live = await open(kind, fps, more);
    t.after(live.close);
    await h.setCamera("people=16&pan=0&tilt=0");
    await turn(true);
    const first = await eventually(async () => (await track()).state === "following", "bám");
    const middle = await eventually(async () => Math.abs((await camera()).offset[0]) < 0.1, "mặt vào giữa");
    await h.setCamera("people=0&walk=25:14");
    let [worst, still, turning] = [0, 0, 0];
    for (const begin = Date.now(); Date.now() - begin < 12000; ) {
      await wait(20);
      const now = await camera();
      if (Date.now() - begin < 3000) continue;
      worst = Math.max(worst, Math.abs(now.offset[0]));
      now.moving ? turning++ : still++;
    }
    const result = { "nhịp nguồn": Math.round((live.reel.shots / (performance.now() - live.reel.since)) * 1000), "thấy mặt sau": first, "vào giữa sau": first + middle, "lệch nhất": Math.round(worst * 100) / 100, "đứng %": Math.round((still / (still + turning)) * 100) };
    result["nguồn im"] = await stall(() => (kind === "rtsp" ? (live.source.on = false) : live.source.child.kill()));
    await live.close();
    const again = await open(kind, fps, more);
    t.after(again.close);
    await turn(true);
    result["hình đứng"] = [];
    for (let i = 0; i < 3; i++) {
      result["hình đứng"].push(await stall(() => (again.reel.frozen = true)));
      again.reel.frozen = false;
    }
    // Trường hợp xấu nhất: hình đứng đúng lúc camera vừa quay.
    await eventually(async () => !(await camera()).moving, "nghỉ");
    result["hình đứng lúc vừa quay"] = await stall(() => (again.reel.frozen = true), 1);
    again.reel.frozen = false;
    const [id] = children();
    await turn(false);
    await until(() => children().includes(id), false);
    console.log(kind, fps, more ?? "", JSON.stringify(result));
    assert.ok(worst < 0.42, `${worst}`);
    assert.ok(result["nguồn im"] < 500 && Math.max(...result["hình đứng"]) < 500 && result["hình đứng lúc vừa quay"] < 900, JSON.stringify(result));
  });
}

test("luồng quá thưa thì nói rõ và không lái", { skip: !ffmpeg, timeout: 60_000 }, async (t) => {
  for (const kind of ["rtsp", "srt"]) {
    const live = await open(kind, 8);
    t.after(live.close);
    await h.setCamera("people=16&pan=0&tilt=0");
    await turn(true);
    await eventually(async () => ((t) => t.state === "failed" && t.problem === "slow")(await track()), `${kind} báo hình quá thưa`);
    await wait(1500);
    const seen = [];
    for (const begin = Date.now(); Date.now() - begin < 3000; await wait(20)) {
      const now = [(await track()).state, (await camera()).moving].join();
      if (now !== seen.at(-1)) seen.push(now);
    }
    assert.deepEqual(seen, ["failed,false"], kind);
    await live.close();
  }
});

test("camera SRT đòi giữ hình quá lâu thì từ chối", { skip: !ffmpeg, timeout: 60_000 }, async (t) => {
  const live = await open("srt", 25, "&latency=300000");
  t.after(live.close);
  await turn(true);
  await eventually(async () => (await track()).problem === "slow", "báo trễ quá lâu");
});

test("nối vào giữa luồng, và app bị tắt ngang thì ffmpeg chết theo", { skip: !ffmpeg, timeout: 60_000 }, async (t) => {
  // Mỗi giây một hình I, nối vào lúc nào cũng phải ra hình.
  const live = await open("rtsp", 25);
  t.after(live.close);
  await h.setCamera("people=16&pan=0&tilt=0");
  for (let i = 0; i < 3; i++) {
    await wait(330);
    await turn(true);
    await eventually(async () => (await track()).state === "following", "bám", 6);
    await turn(false);
    await until(() => children().length, 0);
  }
  await turn(true);
  await eventually(async () => (await track()).state === "following", "bám");
  const [id] = children();
  assert.ok(id);
  await h.killApp();
  await until(() => execFileSync("tasklist", ["/fi", `PID eq ${id}`, "/nh", "/fo", "csv"], { encoding: "utf8" }).includes(`"${id}"`), false);
});
