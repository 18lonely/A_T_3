// Đọc và điều khiển cửa sổ Windows của app thử, vì trình duyệt không thấy được cửa sổ, khay hệ thống
// hay nút X. Giữ một PowerShell chạy sẵn, vì mỗi lần mở mới mất cả giây.
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";

const SETUP = `
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class Rmd {
  delegate bool Each(IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr w, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr w, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr w, int i);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr w, uint m, IntPtr a, IntPtr b);
  public static string List(uint wanted) {
    var lines = new List<string>();
    EnumWindows((w, l) => {
      uint pid; GetWindowThreadProcessId(w, out pid);
      if (pid == wanted) {
        var title = new StringBuilder(256); GetWindowTextW(w, title, 256);
        var name = new StringBuilder(256); GetClassNameW(w, name, 256);
        lines.Add(w + "\\t" + IsWindowVisible(w) + "\\t" + ((GetWindowLongW(w, -20) & 8) != 0) + "\\t" + name + "\\t" + title);
      }
      return true;
    }, IntPtr.Zero);
    return string.Join("\\n", lines);
  }
  public static bool Post(long w, uint m, long a, long b) { return PostMessageW((IntPtr)w, m, (IntPtr)a, (IntPtr)b); }
}
'@
`;
const DONE = "--xong--";

let shell;
let queue = Promise.resolve();
function start() {
  const child = spawn("powershell", ["-NoProfile", "-NonInteractive", "-Command", "-"], { stdio: ["pipe", "pipe", "ignore"] });
  process.once("exit", () => child.kill());
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  child.stdin.write(`${SETUP}\n`);
  // Không giữ tiến trình kiểm thử lại khi mọi ca đã xong.
  child.unref();
  child.stdin.unref?.();
  child.stdout.unref?.();
  return { child, lines };
}
const ask = (script) =>
  (queue = queue.then(async () => {
    shell ??= start();
    shell.child.stdout.ref?.();
    shell.child.stdin.write(`${script}; '${DONE}'\n`);
    const out = [];
    for (;;) {
      const { value, done } = await shell.lines.next();
      if (done) throw new Error("PowerShell đã dừng");
      if (value === DONE) break;
      out.push(value);
    }
    shell.child.stdout.unref?.();
    return out;
  }));

/** Mọi cửa sổ cấp cao nhất của tiến trình. */
export async function windows(pid) {
  const lines = await ask(`[Rmd]::List(${pid})`);
  return lines.filter(Boolean).map((line) => {
    const [id, visible, topmost, name, title] = line.split("\t");
    return { id, visible: visible === "True", topmost: topmost === "True", name, title };
  });
}

const MAIN = "RecMedia Director";
/** Cửa sổ chính và ô trạng thái có đang hiện hay không. */
export async function shown(pid) {
  const all = await windows(pid);
  const mini = all.find((w) => w.visible && w.title.endsWith(` · ${MAIN}`));
  return { main: all.some((w) => w.visible && w.title === MAIN), mini: mini?.title.replace(` · ${MAIN}`, "") ?? null };
}

const post = (id, message, a = 0, b = 0) => ask(`[void][Rmd]::Post(${id}, ${message}, ${a}, ${b})`);
const find = async (pid, test, what) => {
  const found = (await windows(pid)).find(test);
  if (!found) throw new Error(`không thấy ${what}`);
  return found.id;
};
const WM_CLOSE = 0x10;
/** Như bấm nút X. `taskkill` gửi cả tới các cửa sổ ẩn của khay, nên không giống người bấm. */
export const closeWindow = async (pid) => post(await find(pid, (w) => w.title === MAIN, "cửa sổ chính"), WM_CLOSE);
export const closeMini = async (pid) =>
  post(await find(pid, (w) => w.visible && w.title.endsWith(` · ${MAIN}`), "ô trạng thái"), WM_CLOSE);

const tray = (pid) => find(pid, (w) => w.name === "tray_icon_app", "biểu tượng khay");
/** Đúng tin nhắn Windows gửi cho app khi bấm chuột trái vào biểu tượng khay. */
export const clickTray = async (pid) => post(await tray(pid), 6002, 0, 0x202);
/**
 * Chọn "Thoát app…" trong menu khay. Mã lệnh của menu đếm từ 1000 theo thứ tự tạo: dòng trạng thái,
 * đường kẻ, Mở cửa sổ, Thoát app.
 */
export const quitFromTray = async (pid) => post(await tray(pid), 0x111, 1003);
export const openFromTray = async (pid) => post(await tray(pid), 0x111, 1002);
