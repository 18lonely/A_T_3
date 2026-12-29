// Mở EXE thật và vMix giả lập cho các file kiểm thử.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { chromium } from "playwright-core";

/** App được thử. Đặt `RECMEDIA_DIRECTOR_EXE` để thử bản phát hành hoặc bản đã cài. */
const APP = process.env.RECMEDIA_DIRECTOR_EXE ?? join(import.meta.dirname, "../target/debug/recmedia-director.exe");
export const appFolder = dirname(APP);
const bin = (name) => (name === "recmedia-director" ? APP : join(import.meta.dirname, "../target/debug", `${name}.exe`));
const shots = process.env.SHOTS;
if (shots) mkdirSync(shots, { recursive: true });

/** Chờ tới khi `read` trả về đúng giá trị mong đợi. */
export async function until(read, expected) {
  const wanted = JSON.stringify(expected);
  let last;
  for (let i = 0; i < 60; i++) {
    last = JSON.stringify(await read());
    if (last === wanted) return;
    await new Promise((ok) => setTimeout(ok, 50));
  }
  assert.equal(last, wanted);
}

/**
 * Mỗi file dùng cổng riêng để chạy song song được. `push` là cổng tally app sẽ nối. Mặc định là
 * một cổng đóng, để app không nhận nhầm tally từ vMix giả lập của file khác.
 */
export function harness({ http, cdp, push = 1, env = {} }) {
  const folder = mkdtempSync(join(tmpdir(), "rmd-"));
  const h = {
    folder,
    page: null,
    async startSim(...args) {
      h.sim = spawn(bin("vmix-sim"), ["--port", http, ...args].map(String));
      await new Promise((ok, fail) => {
        h.sim.stdout.once("data", ok);
        h.sim.stderr.once("data", (d) => fail(new Error(`vmix-sim: ${d}`)));
      });
    },
    stopSim: () => stop(h.sim),
    /** Camera VISCA, máy nhận tally và nguồn hình giả lập, tám cổng liền nhau từ `first`. */
    async startDevices(first) {
      const names = ["sony", "udp", "tcp", "tally-udp", "tally-tcp", "web", "rtsp", "srt"];
      h.ports = Object.fromEntries(names.map((name, index) => [name, first + index]));
      h.devices = spawn(bin("device-sim"), names.flatMap((name) => [`--${name}`, String(h.ports[name])]));
      await new Promise((ok, fail) => {
        h.devices.stdout.once("data", ok);
        h.devices.stderr.once("data", (d) => fail(new Error(`device-sim: ${d}`)));
      });
      const get = async (path) => (await fetch(`http://127.0.0.1:${h.ports.web}${path}`)).json();
      /** Các gói một thiết bị đã nhận: `at` là mili giây từ lúc mở, `hex`, `text`. */
      h.seen = async (device) => (await get("/_seen")).filter((packet) => packet.device === device);
      h.cameras = () => get("/_cameras");
      h.setCamera = (query) => fetch(`http://127.0.0.1:${h.ports.web}/_set?${query}`);
    },
    /** Mọi yêu cầu vMix giả lập đã nhận, dạng "số_lần yêu_cầu". */
    requests: async () => (await fetch(`http://127.0.0.1:${http}/_requests`)).text(),
    async call(query) {
      const response = await fetch(`http://127.0.0.1:${http}/api/?${query}`);
      assert.equal(response.status, 200, query);
    },
    async startApp() {
      h.app = spawn(bin("recmedia-director"), [], {
        env: {
          ...process.env,
          ...env,
          RECMEDIA_DIRECTOR_PUSH_PORT: String(push),
          RECMEDIA_DIRECTOR_CONFIG: folder,
          WEBVIEW2_USER_DATA_FOLDER: join(folder, "webview"),
          WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${cdp}`,
        },
      });
      for (let i = 0; ; i++) {
        try {
          h.browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdp}`);
          break;
        } catch (error) {
          if (i > 40) throw error;
          await new Promise((ok) => setTimeout(ok, 250));
        }
      }
      h.page = h.browser.contexts()[0].pages()[0];
      h.page.setDefaultTimeout(6000);
      await h.page.locator(".app").waitFor();
      /*
       * Hộp thoại chọn file của Windows được thay bằng `h.pick`. Thay `fetch` trong trang chứ không
       * chặn ở tầng mạng: với WebView2, việc chặn qua trình gỡ lỗi lúc có tác dụng lúc không.
       */
      await h.page.evaluate(() => {
        const real = window.fetch;
        window.fetch = (url, init) =>
          /ipc\.localhost\/pick_/.test(String(url))
            ? Promise.resolve(
                new Response(JSON.stringify(window.picked ?? null), {
                  headers: { "Content-Type": "application/json", "Tauri-Response": "ok" },
                }),
              )
            : real(url, init);
      });
    },
    /** Đường dẫn trả về cho lần chọn file kế tiếp. */
    pick: (path) => h.page.evaluate((path) => void (window.picked = path), path),
    /** Mở app lần nữa với cùng thư mục cấu hình. Trả về mã thoát của lần mở đó. */
    async launchAgain() {
      const again = spawn(bin("recmedia-director"), [], { env: { ...process.env, ...env, RECMEDIA_DIRECTOR_CONFIG: folder } });
      return new Promise((ok) => again.once("exit", ok));
    },
    /** Tắt ngang tiến trình, giống lúc mất điện. */
    async killApp() {
      await h.browser?.close();
      await stop(h.app);
    },
    async stopAll() {
      await h.killApp();
      await h.stopSim();
      await stop(h.devices);
      // WebView2 nhả file chậm hơn tiến trình chính một chút.
      rmSync(folder, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
    },
    shot: async (name) => shots && h.page.screenshot({ path: join(shots, `${name}.png`) }),
    see: (text) => h.page.getByText(text, { exact: false }).first().waitFor(),
  };
  return h;
}

async function stop(child) {
  if (!child || child.exitCode !== null || child.signalCode !== null) return;
  const done = new Promise((ok) => child.once("exit", ok));
  child.kill();
  await done;
}
