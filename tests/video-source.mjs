// Nguồn RTSP và SRT như camera thật, để thử với ffmpeg thật: hình H.264 do chính ffmpeg đó nén. Chỉ
// nghe trên 127.0.0.1.
import { spawn } from "node:child_process";
import { createServer } from "node:net";

const wait = (ms) => new Promise((ok) => setTimeout(ok, ms));

/** `input` là tham số trước `-i -` cho biết hình đưa vào `stdin` là gì. */
function encoder(ffmpeg, input, fps, output) {
  const child = spawn(
    ffmpeg,
    // prettier-ignore
    ["-hide_banner", "-loglevel", "error", "-fflags", "nobuffer", "-probesize", "32",
      "-use_wallclock_as_timestamps", "1", ...input, "-i", "-", "-fps_mode", "passthrough",
      "-c:v", "libx264", "-preset", "ultrafast", "-tune", "zerolatency", "-pix_fmt", "yuv420p", "-g", String(fps),
      "-x264-params", "aud=1:repeat-headers=1", "-flush_packets", "1", ...output],
    { stdio: ["pipe", "pipe", "ignore"], windowsHide: true },
  );
  child.stdin.on("error", () => {});
  return child;
}

/**
 * Tách từng hình (access unit): mỗi hình bắt đầu bằng một AUD. Hết dữ liệu vài mili giây cũng là hết hình,
 * để không giữ hình lại tới hình sau như camera thật không làm.
 */
function splitter(each) {
  let held = Buffer.alloc(0);
  let pause;
  const mark = Buffer.from([0, 0, 0, 1, 9]);
  return (bytes) => {
    clearTimeout(pause);
    held = Buffer.concat([held, bytes]);
    for (let next; (next = held.indexOf(mark, 4)) > 0; held = held.subarray(next)) each(held.subarray(0, next));
    pause = setTimeout(() => (each(held), (held = Buffer.alloc(0))), 4);
  };
}

function units(picture) {
  const list = [];
  for (let at = 0, start = -1; at <= picture.length; at++) {
    const code = at === picture.length || (picture[at] === 0 && picture[at + 1] === 0 && picture[at + 2] === 1);
    if (!code) continue;
    if (start >= 0) {
      let end = at;
      while (end > start && picture[end - 1] === 0) end--;
      list.push(picture.subarray(start, end));
    }
    start = at + 3;
    at += 2;
  }
  return list;
}

/** RFC 6184: gói nguyên, hoặc chia mảnh FU-A. */
function packets(unit, last) {
  if (unit.length <= 1300) return [[last, unit]];
  const out = [];
  for (let at = 1; at < unit.length; at += 1300) {
    const end = at + 1300 >= unit.length;
    const head = Buffer.from([(unit[0] & 0xe0) | 28, (at === 1 ? 0x80 : 0) | (end ? 0x40 : 0) | (unit[0] & 0x1f)]);
    out.push([last && end, Buffer.concat([head, unit.subarray(at, at + 1300)])]);
  }
  return out;
}

/** Máy chủ RTSP qua TCP. `stream.on` tắt thì im mà không đóng. Gọi `shot` mỗi lần đưa vào một hình. */
export async function rtsp(ffmpeg, port, input, fps) {
  const child = encoder(ffmpeg, input, fps, ["-f", "h264", "pipe:1"]);
  const taken = [];
  const stream = { child, on: true, shot: () => taken.push(performance.now()), close: () => (child.kill(), server.close()) };
  const viewers = new Set();
  let [sequence, headers] = [0, null];
  child.stdout.on(
    "data",
    splitter((picture) => {
      const list = units(picture).filter((unit) => (unit[0] & 0x1f) !== 9);
      headers ??= [7, 8].map((kind) => list.find((unit) => (unit[0] & 0x1f) === kind).toString("base64"));
      // Như camera thật: dấu thời gian là lúc chụp, dù nhịp có xê dịch.
      const stamp = Math.round(taken.shift() * 90) >>> 0;
      if (!stream.on) return;
      const whole = list.flatMap((unit, at) => packets(unit, at === list.length - 1));
      const bytes = whole.map(([last, body]) => {
        const head = Buffer.alloc(16);
        head.write("$");
        head.writeUInt16BE(body.length + 12, 2);
        head.writeUInt16BE((0x80 << 8) | 96 | (last ? 0x80 : 0), 4);
        head.writeUInt16BE(sequence++ & 0xffff, 6);
        head.writeUInt32BE(stamp, 8);
        return Buffer.concat([head, body]);
      });
      for (const viewer of viewers) viewer.write(Buffer.concat(bytes));
    }),
  );
  const server = createServer((socket) => {
    socket.on("error", () => {}).on("close", () => viewers.delete(socket));
    let held = "";
    socket.on("data", async (bytes) => {
      held += bytes.toString("latin1");
      for (let end; (end = held.indexOf("\r\n\r\n")) >= 0; ) {
        const ask = held.slice(0, end);
        held = held.slice(end + 4);
        if (ask.startsWith("$")) continue;
        const method = ask.split(" ")[0];
        const say = (more, body = "") =>
          socket.write(`RTSP/1.0 200 OK\r\nCSeq: ${/CSeq: (\d+)/i.exec(ask)[1]}\r\n${more}Content-Length: ${body.length}\r\n\r\n${body}`);
        while (!headers) await wait(20);
        if (method === "DESCRIBE")
          say(
            "Content-Type: application/sdp\r\n",
            `v=0\r\no=- 0 0 IN IP4 127.0.0.1\r\ns=truong quay ao\r\nc=IN IP4 127.0.0.1\r\nt=0 0\r\nm=video 0 RTP/AVP 96\r\n` +
              `a=rtpmap:96 H264/90000\r\na=fmtp:96 packetization-mode=1;sprop-parameter-sets=${headers.join(",")}\r\na=control:track1\r\n`,
          );
        else if (method === "SETUP") say("Transport: RTP/AVP/TCP;unicast;interleaved=0-1\r\nSession: 7\r\n");
        else if (method === "PLAY") (say("Session: 7\r\n"), viewers.add(socket));
        else say("Public: OPTIONS, DESCRIBE, SETUP, PLAY, TEARDOWN, GET_PARAMETER\r\n");
      }
    });
  });
  await new Promise((ok) => server.listen(port, "127.0.0.1", ok));
  return stream;
}

/** Camera SRT chờ app nối vào. */
export function srt(ffmpeg, port, input, fps, more = "") {
  const output = ["-f", "mpegts", "-muxdelay", "0", "-muxpreload", "0", `srt://127.0.0.1:${port}?mode=listener${more}`];
  const child = encoder(ffmpeg, input, fps, output);
  return { child, close: () => child.kill() };
}
