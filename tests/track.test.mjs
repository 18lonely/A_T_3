// Tự động bám khuôn mặt trên EXE thật (F-24): khai báo, thẻ camera, trang PTZ của máy tính bảng. Chỉ
// với camera ảo khép kín trên 127.0.0.1: camera quay thì khuôn mặt vẽ trong hình dịch theo.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";
import { harness, until } from "./app.mjs";

const HTTP = 20088;
const PUSH = 20089;
const WEB = 20090;
const PIN = "482913";
const SECRET = "mat-khau-7391";
const FFMPEG = join(import.meta.dirname, "../target/debug/fake-ffmpeg.exe");
const h = harness({ http: HTTP, cdp: 21333, push: PUSH, env: { RECMEDIA_DIRECTOR_FFMPEG: FFMPEG } });
const { shot } = h;
let page;
let browser;
let tablet;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const panel = () => page.getByRole("complementary", { name: "PTZ" });
const card = (name, scope = panel()) => scope.getByRole("region", { name, exact: true });
const box = (name, scope) => card(name, scope).getByRole("group", { name: "Tự động bám khuôn mặt" }).first();
const camera = async (wire) => (await h.cameras())[wire];
const track = async (index = 0) => (await invoke("ptz")).cameras[index].track;
const url = (wire) => `http://127.0.0.1:${h.ports.web}/_picture/${wire}.jpg`;
const snap = async (name) => process.env.SHOTS && tablet.screenshot({ path: join(process.env.SHOTS, `${name}.png`) });

/** Chờ tới khi `check` đúng. Bám và mất mặt cần nhiều giây hơn `until`. */
async function eventually(check, what, seconds = 12) {
  const begin = Date.now();
  while (!(await check())) {
    assert.ok(Date.now() - begin < seconds * 1000, `không thấy: ${what}, ${JSON.stringify(await track())}`);
    await new Promise((ok) => setTimeout(ok, 50));
  }
  return Date.now() - begin;
}
const centred = (wire) => async () => Math.abs((await camera(wire)).offset[0]) < 0.1;
const state = (name, index) => async () => (await track(index)).state === name;
/** Mã các fake-ffmpeg đang chạy. Lấy theo tên, vì bài thử không giữ tiến trình đó. */
const ffmpegs = () =>
  execFileSync("tasklist", ["/fi", "imagename eq fake-ffmpeg.exe", "/nh", "/fo", "csv"], { encoding: "utf8" })
    .split("\n")
    .filter((line) => line.includes("fake-ffmpeg"))
    .map((line) => line.split('","')[1]);

before(async () => {
  browser = await chromium.launch({ channel: "msedge" });
  await h.startDevices(20100);
  await h.startSim("--push-port", PUSH);
  await h.startApp();
  page = h.page;
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
});
after(async () => {
  await browser?.close();
  await h.stopAll();
});

test("khai báo: địa chỉ hình, hành vi khi lên sóng và khi mất mặt, lưu đúng", async () => {
  await button("PTZ").click();
  await button("Thêm camera", panel()).click();
  const add = async (name, wire, port, more) => {
    await button("Thêm camera", dialog()).click();
    const form = dialog();
    await form.getByLabel("Tên camera", { exact: true }).fill(name);
    await form.getByLabel("Kiểu kết nối").selectOption(wire);
    await form.getByLabel("Địa chỉ IP").fill("127.0.0.1");
    await form.getByLabel("Cổng").fill(String(port));
    await more?.(form);
    await button("Lưu camera", form).click();
    await dialog().getByText(name, { exact: true }).waitFor();
  };
  await add("Cam bục", "tcp", h.ports.tcp, async (form) => {
    const own = form.getByRole("group", { name: "Tự động bám khuôn mặt" });
    await own.getByText("Chưa chọn input để bật đèn tally").waitFor();
    // Input 5 của show mẫu không lên sóng.
    await form.getByLabel("Input để bật đèn tally").selectOption({ index: 5 });
    await own.getByText("Chưa chọn input để bật đèn tally").waitFor({ state: "detached" });
    await own.getByLabel("Địa chỉ hình của camera").fill(url("tcp").replace("//", `//quay:${SECRET}@`));
    await button("Về preset", own).click();
    await own.getByLabel("Preset sẽ về").selectOption("3");
    await button("Bình thường", own).click();
    await own.getByText("Khán giả sẽ thấy").waitFor();
    await own.scrollIntoViewIfNeeded();
    await shot("t1-khai-bao");
    await button("Nhẹ nhàng", own).click();
  });
  await add("Cam rộng", "udp", h.ports.udp);
  await button("Đóng", page.locator("dialog footer")).click();
  const saved = JSON.parse(readFileSync(join(h.folder, "ptz.json"), "utf8")).cameras.map((c) => c.track);
  assert.deepEqual(saved[0], { picture: url("tcp").replace("//", `//quay:${SECRET}@`), onAir: "gentle", lost: "preset", lostPreset: 3 });
  assert.equal(saved[1].picture, "");
  await card("Cam rộng").getByText("chưa khai địa chỉ hình").waitFor();
});

test("bật trên thẻ camera thì camera đưa mặt vào giữa, trạng thái có chữ", async () => {
  await h.setCamera("people=16");
  const own = box("Cam bục");
  await own.scrollIntoViewIfNeeded();
  await button("Bật", own).click();
  const took = await eventually(centred("tcp"), "mặt vào giữa");
  console.log(`mặt vào giữa sau ${took} ms`);
  await own.locator('.track-note[data-following="true"]').getByText("Đang bám.").waitFor();
  await own.getByText("Đang giữ khuôn mặt ở giữa khung hình.").waitFor();
  await shot("t2-dang-bam");
  // Người đi qua lại thì vẫn ở trong hình.
  await h.setCamera("people=16&walk=12:10");
  let worst = 0;
  for (const begin = Date.now(); Date.now() - begin < 8000; ) worst = Math.max(worst, Math.abs((await camera("tcp")).offset[0]));
  console.log(`người đi qua lại: lệch nhiều nhất ${worst.toFixed(2)} khung`);
  assert.ok(worst < 0.35, `${worst}`);
});

test("tay người giành camera ngay, tự bám nghỉ rồi chạy lại", async () => {
  await h.setCamera("people=0&walk=30:14");
  await eventually(state("following"), "đang bám");
  const arrow = button("Quay lên", card("Cam bục"));
  await arrow.scrollIntoViewIfNeeded();
  const at = await arrow.boundingBox();
  await page.mouse.move(at.x + 10, at.y + 10);
  await page.mouse.down();
  await until(async () => (await camera("tcp")).tilt > 0, true);
  assert.equal((await camera("tcp")).pan, 0, "chỉ quay theo tay");
  await box("Cam bục").getByText("Có người vừa điều khiển tay").waitFor();
  await shot("t3-tam-dung");
  await page.mouse.up();
  await until(async () => (await camera("tcp")).moving, false);
  const waited = await eventually(async () => (await track()).state !== "hand", "hết nghỉ");
  assert.ok(waited > 3000 && waited < 4800, `${waited} ms`);
  await h.setCamera("camera=tcp&pan=0&tilt=0");
  await eventually(state("following"), "bám lại");
});

test("bấm dồn dập trước khi giao diện vẽ lại: lần cuối thắng", async () => {
  const click = (names) =>
    box("Cam bục").evaluate((group, names) => {
      const find = (name) => [...group.querySelectorAll("button")].find((b) => b.textContent === name);
      for (const name of names) find(name).click();
    }, names);
  await click(["Tắt", "Bật", "Tắt"]);
  await until(async () => (await track()).on, false);
  await click(["Bật", "Tắt", "Bật"]);
  await until(async () => (await track()).on, true);
  await page.waitForTimeout(300);
  assert.equal((await track()).on, true);
  assert.equal(await button("Bật", box("Cam bục")).getAttribute("aria-pressed"), "true");
});

test("lưu form khai báo không trả lại những gì vừa đổi ở nơi khác", async () => {
  await button("Khai báo camera", panel()).click();
  await button("Sửa Cam bục", dialog()).click();
  await dialog().getByLabel("Tên camera", { exact: true }).fill("Cam bục 1");
  const id = (await invoke("ptz")).cameras[0].id;
  await invoke("ptz_command", { camera: id, command: { cmd: "speed", value: 83 } });
  await invoke("ptz_command", { camera: id, command: { cmd: "trackedit", value: { onAir: "still" } } });
  await button("Lưu camera", dialog()).click();
  await dialog().getByText("Cam bục 1", { exact: true }).waitFor();
  await button("Đóng", page.locator("dialog footer")).click();
  const [own] = (await invoke("ptz_setup")).cameras;
  assert.deepEqual([own.name, own.speed, own.track.onAir, own.track.lostPreset], ["Cam bục 1", 83, "still", 3]);
  assert.equal((await track()).on, true, "sửa tên thì tự bám vẫn chạy");
  await invoke("ptz_command", { camera: id, command: { cmd: "trackedit", value: { onAir: "gentle" } } });
});

test("trạng thái đổi thì các nút điều khiển tay không nhảy chỗ", async () => {
  const top = () => button("Quay lên", card("Cam bục 1")).evaluate((el) => el.offsetTop);
  await eventually(state("following"), "đang bám");
  const places = [await top()];
  await h.setCamera("people=");
  await eventually(state("lost"), "mất mặt");
  places.push(await top());
  await button("Tắt", box("Cam bục 1")).click();
  await until(async () => (await track()).on, false);
  places.push(await top());
  await h.setCamera("people=0&pan=0&tilt=0");
  await button("Bật", box("Cam bục 1")).click();
  await eventually(state("following"), "bám lại");
  assert.deepEqual(new Set(places).size, 1, places.join());
});

test("không có hình thì thẻ nói lý do, có hình lại thì tự chạy tiếp", async () => {
  const own = box("Cam bục 1");
  for (const [feed, text, name] of [
    ["missing", "Camera không có hình ở đường dẫn này", "t4-khong-co-hinh"],
    ["login", "Camera đòi đăng nhập", null],
    ["hang", "Camera không gửi hình", null],
  ]) {
    await h.setCamera(`camera=tcp&feed=${feed}`);
    await own.getByText(text).waitFor({ timeout: 9000 });
    await own.locator('.track-note[data-warn="true"]').getByText("Chưa bám được.").waitFor();
    if (name) await shot(name);
    await h.setCamera("camera=tcp&feed=live");
    await eventually(async () => ["searching", "following"].includes((await track()).state), "chạy lại");
  }
});

// Máy tính bảng

test("trang PTZ trên máy tính bảng: bật, chỉnh, thấy cùng trạng thái, không thấy địa chỉ hình", async () => {
  assert.equal(await invoke("set_web_pin", { pin: PIN }), true);
  await invoke("set_web", { settings: { enabled: true, lan: false, port: WEB } });
  const context = await browser.newContext({ viewport: { width: 1180, height: 820 }, hasTouch: true, isMobile: true, deviceScaleFactor: 2 });
  tablet = await context.newPage();
  tablet.setDefaultTimeout(6000);
  await tablet.goto(`http://127.0.0.1:${WEB}/`);
  for (const digit of PIN) await button(digit, tablet).tap();
  await button("Vào", tablet).tap();
  await button("PTZ", tablet.locator(".pages")).tap();
  const own = box("Cam bục 1", tablet);
  await own.scrollIntoViewIfNeeded();
  await button("Tắt", own).tap();
  await until(async () => (await track()).on, false);
  await button("Bật", own).tap();
  await until(async () => (await track()).on, true);
  await own.getByRole("button", { name: "Tự động bám khuôn mặt" }).tap();
  await button("Giữ nguyên", own).tap();
  await until(async () => (await track()).lost, "stay");
  assert.equal((await track()).onAir, "gentle", "chỉnh một mục không đụng tới mục khác");
  await eventually(state("following"), "đang bám");
  // App trên máy chính thấy cùng trạng thái.
  await card("Cam bục 1").getByText("Đang bám.").waitFor();
  const text = await tablet.evaluate(async () => (await (await fetch("/api/ptz")).text()) + (await (await fetch("/api/ptz/track")).text()) + document.body.innerText);
  assert.ok(text.includes("Cam bục 1") && !text.includes(SECRET) && !text.includes("_picture"), text);
});

test("vừa mọi cỡ iPad, vùng chạm đủ lớn, tối và sáng", async () => {
  const sizes = { ngang: [1180, 820], doc: [820, 1180], "mini-ngang": [1024, 768], "mini-doc": [768, 1024] };
  const check = async (name) => {
    const small = await tablet.evaluate(() => {
      const seen = [...document.querySelectorAll("button, select, input")].filter((el) => el.checkVisibility());
      const boxes = seen.map((el) => [el.ariaLabel || el.textContent.slice(0, 30), el.getBoundingClientRect()]);
      return boxes.filter(([, box]) => box.width < 44 || box.height < 44).map(([name, box]) => `${name} ${Math.round(box.width)}×${Math.round(box.height)}`);
    });
    assert.deepEqual(small, [], name);
    const wide = await tablet.evaluate(() => {
      const main = document.querySelector(".page");
      const cut = [...document.querySelectorAll(".track-box *")].filter((el) => el.scrollWidth > el.clientWidth + 1 && el.clientWidth > 0);
      return [document.documentElement.scrollWidth - innerWidth, main.scrollWidth - main.clientWidth, cut.map((el) => el.textContent)];
    });
    assert.deepEqual(wide, [0, 0, []], `${name} tràn hoặc cắt chữ`);
    await box("Cam bục 1", tablet).scrollIntoViewIfNeeded();
    await snap(`t5-${name}`);
  };
  for (const [name, [width, height]] of Object.entries(sizes)) {
    await tablet.setViewportSize({ width, height });
    await tablet.waitForTimeout(100);
    await check(name);
  }
  await button("Chuyển sang giao diện sáng", tablet).tap();
  await tablet.setViewportSize({ width: 1180, height: 820 });
  await check("ngang-sang");
  await button("Chuyển sang giao diện sáng").click();
  await box("Cam bục 1").getByRole("button", { name: "Tự động bám khuôn mặt" }).click();
  await box("Cam bục 1").scrollIntoViewIfNeeded();
  await shot("t6-app-sang");
});

test("RTSP qua ffmpeg: bám được, tắt thì ffmpeg cũng tắt", async () => {
  await button("Tắt", box("Cam bục 1")).click();
  await until(async () => (await camera("tcp")).moving, false);
  await h.setCamera("people=12&pan=-6&tilt=0");
  const setup = await invoke("ptz_setup");
  setup.cameras[0].track.picture = `rtsp://quay:${SECRET}@127.0.0.1:${h.ports.rtsp}/tcp`;
  await invoke("set_ptz_setup", { setup });
  const before = ffmpegs();
  await button("Bật", box("Cam bục 1")).click();
  await eventually(centred("tcp"), "mặt vào giữa");
  const own = ffmpegs().filter((id) => !before.includes(id));
  assert.equal(own.length, 1);
  await button("Tắt", box("Cam bục 1")).click();
  await until(() => ffmpegs().includes(own[0]), false);
});

test("Mock Mode tắt tự bám và không đọc hình; nhật ký ghi nguồn Tự bám, không có mật khẩu", async () => {
  await button("Bật", box("Cam bục 1")).click();
  await eventually(state("following"), "đang bám");
  const file = join(h.folder, "thu.rmmock");
  await invoke("save_mock", { path: file });
  await invoke("load_mock", { path: file });
  await until(async () => (await track()).on, false);
  await page.waitForTimeout(300);
  const { pictures } = await camera("tcp");
  await page.waitForTimeout(1200);
  assert.equal((await camera("tcp")).pictures, pictures, "Mock Mode vẫn đọc hình");
  assert.equal(await button("Bật", box("Cam bục 1")).isDisabled(), true);
  await shot("t7-mock");
  await invoke("go_live");
  await page.locator('.chip[data-phase="connected"]').waitFor();
  await button("Nhật ký").click();
  await dialog().getByText("Tự bám").first().waitFor();
  await shot("t8-nhat-ky");
  await button("Đóng", dialog()).first().click();
  const logs = readdirSync(join(h.folder, "logs")).map((name) => readFileSync(join(h.folder, "logs", name), "utf8")).join("");
  assert.ok(logs.includes('"track"') && !logs.includes(SECRET) && !logs.includes("offset"), logs);
});

test("app bị tắt ngang thì ffmpeg chết theo", async () => {
  await eventually(async () => (await invoke("ptz")).cameras[0].state === "ready", "camera sẵn sàng");
  const before = ffmpegs();
  await button("Bật", box("Cam bục 1")).click();
  await eventually(state("following"), "đang bám");
  const own = ffmpegs().filter((id) => !before.includes(id));
  assert.equal(own.length, 1);
  await h.killApp();
  await until(() => ffmpegs().includes(own[0]), false);
  // Camera còn quay thì không ai dừng được nữa, nhưng không còn tiến trình nào đọc hình.
  const { pictures } = await camera("tcp");
  await new Promise((ok) => setTimeout(ok, 500));
  assert.equal((await camera("tcp")).pictures, pictures);
});
