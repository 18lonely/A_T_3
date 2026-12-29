// Camera PTZ trên EXE thật: bảng PTZ, khai báo camera, và trang PTZ của máy tính bảng. Chỉ với camera
// giả lập và vMix giả lập trên 127.0.0.1.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";
import { harness, until } from "./app.mjs";

const HTTP = 19588;
const PUSH = 19589;
const WEB = 19590;
const PIN = "482913";
const h = harness({ http: HTTP, cdp: 20833, push: PUSH });
const { shot, see } = h;
const KEY = "5e1f0000-0000-4000-8000-0000000000";
/** BR-36: mất nguồn điều khiển thì camera dừng trong khoảng này. */
const LIMIT = 500;
let page;
let browser;
let tablet;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const panel = () => page.getByRole("complementary", { name: "PTZ" });
const card = (name, scope = panel()) => scope.getByRole("region", { name, exact: true });
const camera = async (wire) => (await h.cameras())[wire];
const moving = async (wire) => (await camera(wire)).moving;
/** Các gói VISCA, bỏ hai loại đi theo giờ nên xen vào bất cứ lúc nào: câu hỏi thăm và lần nhắc đèn tally. */
const packets = async (wire) =>
  (await h.seen(wire)).map((p) => p.hex).filter((hex) => !hex.endsWith("09 00 02 FF") && !/81 01 7E 0[14] [01]A 00 0[23] FF$/.test(hex));
const vmix = async () => {
  const text = await (await fetch(`http://127.0.0.1:${HTTP}/_commands`)).text();
  const lines = text.split("\n").filter((line) => line && !line.includes("SnapshotInput"));
  return lines.map((line) => line.replace(/^\d+ Function=/, "").replaceAll(KEY, "#"));
};
const snap = async (name) => process.env.SHOTS && tablet.screenshot({ path: join(process.env.SHOTS, `${name}.png`) });
/** Nhấn chuột xuống một nút và giữ. Bảng có thể đang cuộn, nên đưa nút vào tầm nhìn trước. */
async function hold(target) {
  await target.scrollIntoViewIfNeeded();
  const box = await target.boundingBox();
  await page.mouse.move(box.x + 10, box.y + 10);
  await page.mouse.down();
}
const problems = () => page.locator('.toast[data-tone="error"]').allInnerTexts();

before(async () => {
  browser = await chromium.launch({ channel: "msedge" });
  await h.startDevices(19600);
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

async function addCamera(name, fill) {
  await button("Thêm camera", dialog()).click();
  await dialog().getByLabel("Tên camera", { exact: true }).fill(name);
  await fill(dialog());
  await button("Lưu camera", dialog()).click();
  await dialog().getByText(name, { exact: true }).waitFor();
}

test("khai báo camera: VISCA ba kiểu, qua vMix, và địa chỉ ngoài máy bị khóa kèm lý do", async () => {
  await button("PTZ").click();
  await panel().getByText("Chưa khai báo camera nào.").waitFor();
  await button("Thêm camera", panel()).click();
  await dialog().getByRole("tab", { name: "Camera", exact: true }).waitFor();
  const visca = (wire, port) => async (form) => {
    await form.getByLabel("Kiểu kết nối").selectOption(wire);
    await form.getByLabel("Địa chỉ IP").fill("127.0.0.1");
    await form.getByLabel("Cổng").fill(String(port));
  };
  await addCamera("Cam trái", async (form) => {
    await visca("tcp", h.ports.tcp)(form);
    await form.getByLabel("Input để bật đèn tally").selectOption({ label: "2. Cam 2 · Dẫn chương trình" });
    await form.getByLabel("Camera có đèn xanh lá cho Preview").check();
    await form.getByLabel("Tên preset 1", { exact: true }).fill("Bục phát biểu");
    await shot("p1-khai-bao-camera");
  });
  await addCamera("Cam phải", visca("sony", h.ports.sony));
  await addCamera("Cam vMix", async (form) => {
    await button("vMix", form).click();
    await form.getByLabel("Input của camera trong vMix").selectOption({ label: "3. Cam 3 · Khách mời" });
  });
  await addCamera("Cam xa", async (form) => {
    await form.getByLabel("Địa chỉ IP").fill("192.0.2.10");
  });
  await dialog().locator("li", { hasText: "Cam xa" }).getByText("Bị khóa").waitFor();
  await until(() => dialog().locator("li", { hasText: "Sẵn sàng" }).count(), 3);
  await shot("p2-danh-sach-camera");
  await button("Đóng", page.locator("dialog footer")).click();
  // Khai báo nằm trong `ptz.json` của thư mục thử.
  const saved = JSON.parse(readFileSync(join(h.folder, "ptz.json"), "utf8"));
  assert.deepEqual(saved.cameras.map((c) => c.name), ["Cam trái", "Cam phải", "Cam vMix", "Cam xa"]);
});

test("hiện hai camera cùng lúc, đổi camera ở từng ô, ô bị khóa nói rõ lý do", async () => {
  await card("Cam trái").waitFor();
  await card("Cam phải").waitFor();
  await panel().getByLabel("Camera ở ô 2").selectOption({ label: "Cam xa" });
  const far = card("Cam xa");
  await far.getByText("chỉ điều khiển camera và vMix giả lập trên chính máy này (127.0.0.1)").waitFor();
  assert.equal(await button("Quay phải", far).isDisabled(), true);
  await far.scrollIntoViewIfNeeded();
  await shot("p3-camera-bi-khoa");
  // Chọn camera đang ở ô kia thì hai ô đổi chỗ.
  await panel().getByLabel("Camera ở ô 2").selectOption({ label: "Cam trái" });
  await until(() => panel().locator(".ptz-card").evaluateAll((all) => all.map((el) => el.ariaLabel)), ["Cam xa", "Cam trái"]);
  await panel().getByLabel("Camera ở ô 1").selectOption({ label: "Cam trái" });
  await panel().getByLabel("Camera ở ô 2").selectOption({ label: "Cam phải" });
});

test("giữ mũi tên thì quay, thả thì dừng, đúng từng gói; hai camera quay cùng lúc", async () => {
  const left = card("Cam trái");
  const speed = left.getByLabel("Tốc độ");
  await speed.fill("100");
  await until(async () => (await invoke("ptz")).cameras[0].speed, 100);
  const before = (await packets("tcp")).length;
  await hold(button("Quay lên phải", left));
  await until(() => moving("tcp"), true);
  await shot("p4-dang-quay");
  // Giữ lâu hơn hạn 400 ms nhiều lần: camera phải quay liền mạch, không giật.
  await page.waitForTimeout(1300);
  assert.equal(await moving("tcp"), true);
  await page.mouse.up();
  await until(() => moving("tcp"), false);
  assert.deepEqual((await packets("tcp")).slice(before), ["81 01 06 01 18 14 02 01 FF", "81 01 06 01 01 01 03 03 FF"]);

  // Kéo chuột ra ngoài nút rồi mới thả thì vẫn phải dừng.
  await hold(button("Zoom ra", left));
  await until(async () => (await camera("tcp")).zoom, -8);
  await page.mouse.move(5, 300);
  await page.mouse.up();
  await until(() => moving("tcp"), false);

  // Bàn phím: giữ phím cách trên nút là quay, và không chạy phím tắt vMix.
  const commands = (await vmix()).length;
  await button("Quay trái", card("Cam phải")).focus();
  await page.keyboard.down("Space");
  await until(async () => (await camera("sony")).pan < 0, true);
  await page.keyboard.up("Space");
  await until(() => moving("sony"), false);
  assert.equal((await vmix()).length, commands);
});

/** Bắn nhiều sự kiện con trỏ liền nhau trước khi React kịp vẽ lại, như lúc máy bận. */
const dragAtOnce = (moves) =>
  card("Cam trái").locator(".stick").evaluate((stick, moves) => {
    const box = stick.getBoundingClientRect();
    const [x, y] = [box.left + box.width / 2, box.top + box.height / 2];
    const fire = (type, [dx, dy], buttons) =>
      stick.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 1, button: 0, buttons, clientX: x + dx, clientY: y + dy }));
    fire("pointerdown", moves[0], 1);
    for (const move of moves.slice(1)) fire("pointermove", move, 1);
    return window.drop === false ? null : fire("pointerup", moves.at(-1), 0);
  }, moves);

test("joystick ảo: đi theo tay, giá trị cuối luôn tới, máy bận vẫn dừng", async () => {
  const left = card("Cam trái");
  await button("Joystick ảo", left).click();
  const stick = left.locator(".stick");
  await stick.scrollIntoViewIfNeeded();
  const box = await stick.boundingBox();
  const center = [box.x + box.width / 2, box.y + box.height / 2];
  await page.mouse.move(...center);
  await page.mouse.down();
  for (let i = 1; i <= 40; i++) await page.mouse.move(center[0] + i * 3, center[1]);
  await until(async () => (await camera("tcp")).pan, 24);
  await shot("p5-joystick-ao");
  await page.mouse.move(center[0], center[1] - 200);
  await until(async () => ({ ...(await camera("tcp")) }).tilt, 20);
  assert.equal((await camera("tcp")).pan, 0);
  await page.mouse.up();
  await until(() => moving("tcp"), false);

  // Mọi sự kiện tới trong cùng một lượt, có thả tay: camera phải đứng yên, không kẹt ở giá trị giữa.
  const before = (await packets("tcp")).length;
  await dragAtOnce([[0, 0], [30, 0], [60, 0], [90, 0]]);
  await page.waitForTimeout(300);
  assert.equal(await moving("tcp"), false);
  const sent = (await packets("tcp")).slice(before);
  assert.equal(sent.at(-1), "81 01 06 01 01 01 03 03 FF", sent.join("\n"));
  // Chưa thả tay: giá trị cuối phải tới camera dù chỉ có một lần vẽ.
  await page.evaluate(() => (window.drop = false));
  await dragAtOnce([[0, 0], [20, 0], [40, 0], [-300, 0]]);
  await until(async () => (await camera("tcp")).pan, -24);
  await stick.evaluate((el) => el.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, pointerId: 1 })));
  await until(() => moving("tcp"), false);

  // Thanh tốc độ kéo dồn dập: giá trị cuối là giá trị được giữ.
  await left.getByLabel("Tốc độ").evaluate((range) => {
    const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    for (let value = 90; value >= 37; value--) {
      set.call(range, String(value));
      range.dispatchEvent(new Event("input", { bubbles: true }));
    }
  });
  await until(async () => (await invoke("ptz")).cameras[0].speed, 37);
  await page.waitForTimeout(1500);
  assert.equal(await left.getByLabel("Tốc độ").inputValue(), "37");
  await button("Mũi tên", left).click();
});

test("giao diện treo hoặc cửa sổ mất focus khi đang giữ: camera tự dừng trong 500 ms", async () => {
  const right = button("Quay phải", card("Cam trái"));
  const press = async () => {
    await hold(right);
    await until(() => moving("tcp"), true);
  };
  /** Khoảng cách từ gói quay cuối cùng tới gói dừng, theo đồng hồ của camera giả lập. */
  const stopAt = async () => (await h.seen("tcp")).findLast((p) => p.hex.endsWith("03 03 FF")).at;

  await press();
  const started = await stopAt();
  // Cửa sổ mất focus: WebView báo `blur`.
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  await until(() => moving("tcp"), false);
  assert.ok((await stopAt()) > started);
  await page.mouse.up();

  // Trang treo cứng: không gửi được gì nữa, kể cả lệnh dừng. Lõi phải tự biết.
  await press();
  const offset = (await h.seen("tcp")).at(-1).at;
  await page.waitForTimeout(600);
  const hang = page.evaluate(() => {
    const now = performance.now();
    while (performance.now() - now < 1500);
  });
  const begin = Date.now();
  while (await moving("tcp")) {
    assert.ok(Date.now() - begin < 2000, "camera không tự dừng");
    await new Promise((ok) => setTimeout(ok, 5));
  }
  const took = Date.now() - begin;
  console.log(`giao diện treo: dừng sau ${took} ms`);
  assert.ok(took < LIMIT + 30, `${took} ms`);
  assert.ok((await stopAt()) > offset);
  await hang;
  await page.mouse.up();
});

test("preset, STORE, Home, lấy nét; camera qua vMix hỏi trước khi tạo input ảo", async () => {
  const left = card("Cam trái");
  const last = async () => (await packets("tcp")).at(-1);
  await button("Về vị trí Home", left).click();
  await until(last, "81 01 06 04 FF");
  await button("Preset 1, Bục phát biểu", left).click();
  // VISCA qua TCP: preset 1 là số 1 trong camera.
  await until(last, "81 01 04 3F 02 01 FF");
  await button("STORE", left).click();
  await left.getByText("Chọn số 1–8 để lưu vị trí hiện tại.").waitFor();
  await shot("p6-store");
  await button("Lưu vào preset 4", left).click();
  await until(last, "81 01 04 3F 01 04 FF");
  await left.getByText("Đã lưu preset 4").waitFor();
  // STORE chỉ dùng cho một lần chạm.
  await button("Preset 4", left).click();
  await until(last, "81 01 04 3F 02 04 FF");
  await button("Tự động lấy nét", left).click();
  await until(last, "81 01 04 38 02 FF");

  await panel().getByLabel("Camera ở ô 2").selectOption({ label: "Cam vMix" });
  const own = card("Cam vMix");
  assert.equal(await button("Preset 2", own).isDisabled(), true, "chưa lưu thì không gọi được");
  const inputs = (await invoke("connection")).vmix.inputs.length;
  await button("STORE", own).click();
  await button("Lưu vào preset 2", own).click();
  await own.getByText("sẽ tạo thêm một input ảo trong vMix").waitFor();
  await shot("p7-hoi-truoc-khi-tao-input");
  assert.equal((await vmix()).filter((c) => c.startsWith("PTZCreate")).length, 0);
  await button("Tạo input ảo", own).click();
  await own.getByText("Đã lưu preset 2").waitFor();
  await until(async () => (await invoke("connection")).vmix.inputs.length, inputs + 1);
  await button("Preset 2", own).click();
  await until(async () => (await vmix()).at(-1).startsWith("PTZMoveToVirtualInputPosition"), true);
  await button("Quay xuống", own).focus();
  await page.keyboard.down("Enter");
  await until(async () => (await vmix()).at(-1), "PTZMoveDown&Input=#03&Value=0.50");
  await page.keyboard.up("Enter");
  await until(async () => (await vmix()).at(-1), "PTZMoveStop&Input=#03");
  assert.deepEqual(await problems(), []);
});

test("đèn tally trên camera theo input, bật tay được", async () => {
  const left = card("Cam trái");
  const lamps = async () => (({ red, green }) => ({ red, green }))(await camera("tcp"));
  await h.call("Function=PreviewInput&Input=2");
  await until(lamps, { red: false, green: true });
  await h.call("Function=Cut");
  await until(lamps, { red: true, green: false });
  await left.locator('.tag[data-tally="program"]').waitFor();
  await shot("p8-den-tally");
  await button("Tắt", left).click();
  await until(lamps, { red: false, green: false });
  await button("Bật", left).click();
  await until(lamps, { red: true, green: false });
  await button("Theo input", left).click();
});

test("camera mất mạng khi đang giữ: bảng báo mất kết nối, có mạng lại thì lệnh dừng tới ngay", async () => {
  const left = card("Cam trái");
  await hold(button("Quay lên", left));
  await until(() => moving("tcp"), true);
  await h.setCamera("camera=tcp&off=1");
  await page.waitForTimeout(200);
  await page.mouse.up();
  await left.locator('.tag[data-warn="true"]').waitFor();
  await shot("p9-mat-ket-noi");
  assert.equal(await moving("tcp"), true, "camera giả lập còn quay vì chưa nhận gì");
  await h.setCamera("camera=tcp&off=0");
  await until(() => moving("tcp"), false);
  await left.getByText("Sẵn sàng").waitFor();
});

// Máy tính bảng

const tap = (name, scope = tablet) => button(name, scope).tap();
const tabletCard = (name) => card(name, tablet);
async function touchHold(target) {
  // Trang có thể còn cuộn từ bước trước, khi đó điểm chạm rơi vào thanh phát.
  await target.scrollIntoViewIfNeeded();
  const box = await target.boundingBox();
  const touch = await tablet.context().newCDPSession(tablet);
  const points = [{ x: box.x + box.width / 2, y: box.y + box.height / 2 }];
  await touch.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: points });
  return () => touch.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
}

test("trang PTZ trên máy tính bảng: giữ để quay, thả để dừng, preset, chọn camera", async () => {
  assert.equal(await invoke("set_web_pin", { pin: PIN }), true);
  await invoke("set_web", { settings: { enabled: true, lan: false, port: WEB } });
  const context = await browser.newContext({ viewport: { width: 1180, height: 820 }, hasTouch: true, isMobile: true, deviceScaleFactor: 2 });
  tablet = await context.newPage();
  tablet.setDefaultTimeout(6000);
  await tablet.goto(`http://127.0.0.1:${WEB}/`);
  for (const digit of PIN) await tap(digit);
  await tap("Vào");
  await tap("PTZ", tablet.locator(".pages"));
  await tabletCard("Cam trái").waitFor();
  const release = await touchHold(button("Quay phải", tabletCard("Cam trái")));
  await until(() => moving("tcp"), true);
  await page.waitForTimeout(1200);
  assert.equal(await moving("tcp"), true, "giữ lâu vẫn phải quay liền");
  // App trên máy chính thấy camera đang quay.
  assert.equal((await invoke("ptz")).cameras[0].moving, true);
  await snap("p10-ipad-ngang-dang-giu");
  await release();
  await until(() => moving("tcp"), false);
  await tap("Preset 1, Bục phát biểu", tabletCard("Cam trái"));
  await until(async () => (await packets("tcp")).at(-1), "81 01 04 3F 02 01 FF");
  // Máy tính bảng không nhận được địa chỉ mạng của camera.
  const answer = await tablet.evaluate(async () => (await fetch("/api/ptz")).text());
  assert.ok(answer.includes("Cam trái") && !/\d+\.\d+\.\d+\.\d+/.test(answer), answer);
});

test("máy tính bảng rớt mạng khi đang giữ: camera dừng trong 500 ms", async () => {
  const took = [];
  for (let round = 0; round < 3; round++) {
    const release = await touchHold(button("Quay trái", tabletCard("Cam trái")));
    await until(() => moving("tcp"), true);
    await tablet.waitForTimeout(500);
    await tablet.context().setOffline(true);
    const begin = Date.now();
    while (await moving("tcp")) {
      assert.ok(Date.now() - begin < 2000, "camera không tự dừng");
      await new Promise((ok) => setTimeout(ok, 5));
    }
    took.push(Date.now() - begin);
    if (round === 0) await snap("p11-ipad-mat-mang");
    await release();
    await tablet.context().setOffline(false);
    await tablet.locator('.tablet[data-link="live"]').waitFor({ timeout: 10000 });
    await tabletCard("Cam trái").waitFor();
  }
  console.log(`máy tính bảng rớt mạng: dừng sau ${took.join(", ")} ms`);
  assert.ok(Math.max(...took) < LIMIT, took.join());
  // Tắt Web Controller giữa chừng cũng vậy.
  const release = await touchHold(button("Zoom vào", tabletCard("Cam trái")));
  await until(() => moving("tcp"), true);
  await tablet.waitForTimeout(300);
  await invoke("set_web", { settings: { enabled: false, lan: false, port: WEB } });
  await until(() => moving("tcp"), false);
  await release();
  await invoke("set_web", { settings: { enabled: true, lan: false, port: WEB } });
  await tablet.locator('.tablet[data-link="live"]').waitFor({ timeout: 10000 });
});

test("trang PTZ vừa mọi cỡ iPad, vùng chạm đủ lớn, tối và sáng", async () => {
  const sizes = { ngang: [1180, 820], doc: [820, 1180], "mini-ngang": [1024, 768], "mini-doc": [768, 1024] };
  for (const style of ["Mũi tên", "Joystick ảo"]) {
    for (const one of await button(style, tablet).all()) await one.tap();
    for (const [name, [width, height]] of Object.entries(sizes)) {
      await tablet.setViewportSize({ width, height });
      await tabletCard("Cam trái").waitFor();
      const small = await tablet.evaluate(() => {
        const seen = [...document.querySelectorAll('button, select, .stick, input')].filter((el) => el.checkVisibility());
        const boxes = seen.map((el) => [el.ariaLabel || el.textContent.slice(0, 30), el.getBoundingClientRect()]);
        return boxes.filter(([, box]) => box.width < 44 || box.height < 44).map(([name, box]) => `${name} ${Math.round(box.width)}×${Math.round(box.height)}`);
      });
      assert.deepEqual(small, [], `${name} ${style}`);
      const wide = await tablet.evaluate(() => {
        const main = document.querySelector(".page");
        return [document.documentElement.scrollWidth - innerWidth, main.scrollWidth - main.clientWidth];
      });
      assert.deepEqual(wide, [0, 0], `${name} ${style} tràn ngang`);
      // Hai camera cạnh nhau khi máy nằm ngang.
      const [a, b] = await tablet.locator(".ptz-card").evaluateAll((all) => all.map((el) => el.getBoundingClientRect().top));
      if (name.endsWith("ngang")) assert.equal(a, b, name);
      await snap(`p12-${name}-${style === "Mũi tên" ? "mui-ten" : "joystick"}`);
    }
  }
  for (const one of await button("Mũi tên", tablet).all()) await one.tap();
  await tap("Chuyển sang giao diện sáng");
  await tablet.setViewportSize({ width: 1180, height: 820 });
  await snap("p13-ngang-sang");
  await tablet.setViewportSize({ width: 820, height: 1180 });
  await snap("p14-doc-sang");
});

test("giao diện sáng của app, và Mock Mode dừng camera rồi không gửi gì nữa", async () => {
  await button("Chuyển sang giao diện sáng").click();
  await shot("p15-app-sang");
  await panel().getByLabel("Camera ở ô 2").selectOption({ label: "Cam phải" });
  // Lưu trạng thái đang có làm file mock, rồi vào Mock Mode khi camera đang quay và đèn đang sáng.
  const file = join(h.folder, "thu.rmmock");
  await invoke("save_mock", { path: file });
  const release = await touchHold(button("Quay lên", tabletCard("Cam trái")));
  await until(() => moving("tcp"), true);
  assert.equal((await camera("tcp")).red, true);
  await invoke("load_mock", { path: file });
  assert.equal(await moving("tcp"), false);
  assert.equal((await camera("tcp")).red, false);
  await card("Cam trái").getByText("Mock Mode", { exact: true }).waitFor();
  const count = async () => (await Promise.all(["tcp", "sony", "udp"].map((wire) => h.seen(wire)))).flat().length;
  const before = await count();
  assert.equal(await button("Quay lên", card("Cam trái")).isDisabled(), true);
  await assert.rejects(invoke("ptz_command", { camera: (await invoke("ptz")).cameras[0].id, command: { cmd: "home" } }));
  // Lâu hơn nhịp hỏi thăm ba giây.
  await page.waitForTimeout(3600);
  assert.equal(await count(), before, "Mock Mode vẫn gửi gói tin");
  await release();
  await shot("p16-mock");
  await invoke("go_live");
  await card("Cam trái").getByText("Sẵn sàng").waitFor();
});

test("nhật ký ghi ai đã điều khiển camera, và thoát app thì camera dừng", async () => {
  const [file] = readdirSync(join(h.folder, "logs"));
  const rows = readFileSync(join(h.folder, "logs", file), "utf8").trim().split("\n").map((line) => JSON.parse(line));
  const moves = rows.filter((row) => row.function === "PTZMove");
  assert.ok(moves.some((row) => row.source === "app" && row.outcome === "done" && row.item === "Cam trái"));
  assert.ok(moves.some((row) => row.source === "tablet" && row.outcome === "letGo"), "nhật ký phải nói app đã tự dừng");
  assert.ok(rows.some((row) => row.function === "PTZPreset" && row.source === "tablet" && row.item.includes("Bục phát biểu")));
  await button("Nhật ký").click();
  await see("Tự dừng");
  await shot("p17-nhat-ky");
  await button("Đóng", dialog()).first().click();

  const release = await touchHold(button("Quay phải", tabletCard("Cam trái")));
  await until(() => moving("tcp"), true);
  const exited = new Promise((ok) => h.app.once("exit", ok));
  await invoke("quit").catch(() => {});
  await exited;
  assert.equal(await moving("tcp"), false, "app thoát mà camera còn quay");
  assert.equal((await camera("tcp")).red, false);
  await release();
});
