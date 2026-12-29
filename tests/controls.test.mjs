// Gán MIDI và joystick trên EXE thật, chỉ bằng thiết bị ảo trên màn hình (FR-56). App chạy với thư mục
// thử thì không bao giờ mở bàn MIDI hay tay cầm của máy, dù công tắc có bật.
import assert from "node:assert/strict";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";

const HTTP = 19788;
const PUSH = 19789;
const h = harness({ http: HTTP, cdp: 21033, push: PUSH });
const { shot, pick } = h;
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const camera = async () => (await h.cameras()).tcp;
const commands = async () => {
  const text = await (await fetch(`http://127.0.0.1:${HTTP}/_commands`)).text();
  const lines = text.split("\n").filter((line) => line && !line.includes("SnapshotInput"));
  return lines.map((line) => line.replace(/^\d+ Function=/, ""));
};
const last = async () => (await commands()).at(-1);
const rows = () => dialog().getByRole("list", { name: "Các phép gán" }).locator("li");
const tab = (name) => dialog().getByRole("tab", { name, exact: true }).click();
const stick = () => dialog().locator(".stick");

/** Kéo cần ảo, giữ nguyên ở đó. `dx`, `dy` tính theo bán kính. */
async function push(dx, dy) {
  await stick().scrollIntoViewIfNeeded();
  const box = await stick().boundingBox();
  const at = (x, y) => [box.x + box.width / 2 + (x * box.width) / 2, box.y + box.height / 2 - (y * box.height) / 2];
  await page.mouse.move(...at(0, 0));
  await page.mouse.down();
  await page.mouse.move(...at(dx / 2, dy / 2));
  await page.mouse.move(...at(dx, dy));
}

before(async () => {
  await h.startDevices(19800);
  await h.startSim("--push-port", PUSH);
  await h.startApp();
  page = h.page;
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
  const link = { type: "visca", wire: "tcp", host: "127.0.0.1", port: h.ports.tcp, address: 1, firstPreset: 1 };
  await invoke("set_ptz_setup", { setup: { cameras: [{ id: "", name: "Cam trái", link, speed: 100 }] } });
  await until(async () => (await invoke("ptz")).cameras[0].state, "ready");
  await invoke("create_plan", { name: "Đêm nhạc", date: "2026-12-28" });
  for (const [at, name] of ["Mở màn", "Phỏng vấn"].entries()) {
    await invoke("edit_plan", { edit: { type: "insertCue", at, cue: { id: "", name, length: 60, after: "continue", items: [], color: null } } });
  }
  await button("Gán MIDI, joystick, camera").click();
});
after(h.stopAll);

/** Mở form, học tín hiệu bằng `touch`, chọn hành động rồi lưu. */
async function assign(action, touch, fill = async () => {}) {
  await button("Thêm phép gán", dialog()).click();
  await button("Học tín hiệu", dialog()).click();
  await dialog().getByText("Đang chờ… Bấm để thôi").waitFor();
  await touch();
  await button("Học lại", dialog()).waitFor();
  await dialog().getByLabel("Tìm hành động").fill(action);
  await dialog().getByRole("option", { name: action, exact: true }).first().click();
  await fill(dialog());
  await button("Lưu phép gán", dialog()).click();
  await button("Thêm phép gán", dialog()).waitFor();
}

test("joystick: học cần bằng cách đẩy, hai trục lái hai việc, thả tay thì camera dừng", async () => {
  await tab("Joystick");
  await dialog().getByText("Chưa có phép gán nào.").waitFor();
  await dialog().getByText("Joystick ảo", { exact: true }).click();
  await assign("Pan", async () => {
    await push(1, 0);
    await shot("c1-hoc-tin-hieu");
    await page.mouse.up();
  });
  await assign("Tilt", async () => {
    await push(0, 1);
    await page.mouse.up();
  }, async (form) => {
    await form.getByLabel(/^Độ nhạy/).fill("2");
    await shot("c2-them-phep-gan");
  });
  await until(() => rows().count(), 2);
  await push(1, 0);
  await until(async () => (await camera()).pan, 24);
  // Cần đứng yên ở chỗ lệch: camera vẫn quay liền, không tự dừng vì hết hạn 400 ms.
  await page.waitForTimeout(1200);
  assert.equal((await camera()).pan, 24);
  await page.mouse.up();
  await until(async () => (await camera()).moving, false);
  // Độ nhạy 2: nửa hành trình đã hết tốc.
  await push(0, -0.72);
  await until(async () => (await camera()).tilt, -20);
  await page.mouse.up();
  await until(async () => (await camera()).moving, false);
});

test("cần ảo: nhiều sự kiện liền nhau trước khi vẽ lại vẫn dừng đúng", async () => {
  await stick().evaluate((el) => {
    const box = el.getBoundingClientRect();
    const fire = (type, dx, buttons) =>
      el.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 1, button: 0, buttons, clientX: box.left + box.width / 2 + dx, clientY: box.top + box.height / 2 }));
    fire("pointerdown", 0, 1);
    for (const dx of [10, 25, 50, 80]) fire("pointermove", dx, 1);
    fire("pointerup", 80, 0);
  });
  await page.waitForTimeout(400);
  assert.equal((await camera()).moving, false);
  // Hộp thoại bị đóng khi đang đẩy cần: không còn ai nhắc lại, camera phải tự dừng.
  await push(-1, 0);
  await until(async () => (await camera()).pan, -24);
  const begin = Date.now();
  await page.evaluate(() => document.querySelector("dialog[open] > footer .primary").click());
  while ((await camera()).moving) {
    assert.ok(Date.now() - begin < 2000);
    await new Promise((ok) => setTimeout(ok, 5));
  }
  const took = Date.now() - begin;
  console.log(`đóng hộp thoại: dừng sau ${took} ms`);
  assert.ok(took < 500, `${took} ms`);
  await page.mouse.up();
  await button("Gán MIDI, joystick, camera").click();
});

test("MIDI: phím chạy GO, núm đặt âm lượng, núm vô tận, lỗi hiện ngay", async () => {
  await tab("MIDI");
  await dialog().getByText("Bàn MIDI ảo", { exact: true }).click().catch(() => {});
  if (!(await button("Phím 36 (kênh 1)", dialog()).isVisible())) await dialog().getByText("Bàn MIDI ảo", { exact: true }).click();
  const key = (number) => button(`Phím ${number} (kênh 1)`, dialog()).click();
  const knob = (value) => dialog().getByLabel("CC 20 (kênh 1)").fill(String(value));
  await assign("GO", () => key(36));
  assert.equal((await invoke("playback")).state, "idle", "đang học thì không chạy lệnh");
  await assign("Âm lượng Master", () => knob(100));
  await assign("Cue kế", () => key(37));
  await assign("Âm lượng input", () => button("Xoay tới một nấc", dialog()).click(), async (form) => {
    await form.getByLabel("Input", { exact: true }).selectOption({ label: "6. Hình hiệu mở đầu.mp4" });
    await form.getByLabel("Kiểu núm").selectOption("twos");
    await form.getByLabel(/^Độ nhạy/).fill("5");
  });
  await key(36);
  await until(async () => (await invoke("playback")).state, "running");
  await key(37);
  await until(async () => (await invoke("playback")).cue === (await invoke("plan")).plan.cues[1].id, true);
  await key(37);
  await page.locator(".toast", { hasText: "Cue kế chưa chạy được" }).waitFor();
  // Xoay núm dồn dập: giá trị cuối luôn tới.
  await dialog().getByLabel("CC 20 (kênh 1)").evaluate((range) => {
    const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    for (let value = 126; value >= 64; value--) {
      set.call(range, String(value));
      range.dispatchEvent(new Event("input", { bubbles: true }));
    }
  });
  await until(last, "SetMasterVolume&Value=50");
  await button("Xoay lùi một nấc", dialog()).click();
  await until(async () => (await last()).endsWith("&Value=95"), true);
  await invoke("stop");
  await shot("c3-midi-toi");
});

test("trùng tín hiệu thì cảnh báo, tắt một cái là hết", async () => {
  await button("Thêm phép gán", dialog()).click();
  await button("Học tín hiệu", dialog()).click();
  await dialog().getByText("Đang chờ… Bấm để thôi").waitFor();
  await button("Phím 36 (kênh 1)", dialog()).click();
  await dialog().getByText("Tín hiệu này đang dùng cho “GO”").waitFor();
  await shot("c4-canh-bao-trung");
  await dialog().getByLabel("Tìm hành động").fill("fade tu preview");
  await button("Lưu phép gán", dialog()).isEnabled();
  await dialog().getByRole("option", { name: "Fade từ Preview", exact: true }).click();
  await button("Lưu phép gán", dialog()).click();
  await dialog().getByText("2 phép gán trùng tín hiệu").waitFor();
  await until(() => rows().filter({ hasText: "Trùng tín hiệu" }).count(), 2);
  await dialog().getByLabel("Dùng Fade từ Preview").uncheck();
  await until(() => rows().filter({ hasText: "Trùng tín hiệu" }).count(), 0);
});

test("xuất rồi nhập phép gán, file lạ bị từ chối", async () => {
  const file = join(h.folder, "phep-gan.json");
  await pick(file);
  await button("Xuất file", dialog()).click();
  await until(() => existsSync(file), true);
  const count = (await invoke("controls")).setup.assignments.length;
  assert.equal(JSON.parse(readFileSync(file, "utf8")).assignments.length, count);
  await button("Xóa GO", dialog()).click();
  await dialog().locator("button.armed").click();
  await until(async () => (await invoke("controls")).setup.assignments.length, count - 1);
  await button("Nhập file", dialog()).click();
  await page.locator(".toast", { hasText: "Đã thêm 1 phép gán" }).waitFor();
  await until(async () => (await invoke("controls")).setup.assignments.length, count);
  const bad = join(h.folder, "la.json");
  writeFileSync(bad, "{}");
  await pick(bad);
  await button("Nhập file", dialog()).click();
  await page.locator(".toast", { hasText: "không phải phép gán do RecMedia Director xuất" }).waitFor();
});

test("bật công tắc trong lúc thử không mở thiết bị nào của máy; giao diện sáng; nhật ký đúng nguồn", async () => {
  await dialog().getByLabel("Dùng bàn MIDI").check();
  await dialog().getByText("Chưa thấy thiết bị nào.").waitFor();
  await page.waitForTimeout(700);
  assert.deepEqual((await invoke("controls")).devices, []);
  await dialog().getByLabel("Dùng bàn MIDI").uncheck();
  await button("Đóng", page.locator("dialog footer")).click();
  await button("Chuyển sang giao diện sáng").click();
  await button("Gán MIDI, joystick, camera").click();
  await tab("Joystick");
  await shot("c5-joystick-sang");
  await tab("Camera");
  await shot("c6-camera-sang");
  await button("Đóng", page.locator("dialog footer")).click();
  const [file] = readdirSync(join(h.folder, "logs"));
  const log = readFileSync(join(h.folder, "logs", file), "utf8").trim().split("\n").map((line) => JSON.parse(line));
  const from = (check) => new Set(log.filter(check).map((row) => row.source));
  assert.deepEqual([...from((row) => row.event === "go")], ["midi"]);
  assert.deepEqual([...from((row) => row.function === "SetVolume")], ["midi"]);
  assert.deepEqual([...from((row) => row.function === "PTZMove")], ["joystick"]);
  await button("Nhật ký").click();
  await page.getByRole("cell", { name: "Joystick" }).first().waitFor();
  await page.getByRole("cell", { name: "MIDI", exact: true }).first().waitFor();
  await shot("c7-nhat-ky");
});
