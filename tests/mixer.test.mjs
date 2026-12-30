// Mixer trên EXE thật: fader, tắt bật, nhóm, ghim và đồng hồ mức, chỉ với vMix giả lập.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";

const HTTP = 19188;
const PUSH = 19189;
const h = harness({ http: HTTP, cdp: 20433, push: PUSH });
const { shot } = h;
const KEY = "5e1f0000-0000-4000-8000-0000000000";
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const mixer = () => page.getByRole("complementary", { name: "Mixer" });
const strip = (name) => mixer().locator(".strip").filter({ has: page.getByRole("slider", { name: `Âm lượng ${name}`, exact: true }) });
const slider = (name) => page.getByRole("slider", { name: `Âm lượng ${name}`, exact: true });
const level = (name) => slider(name).getAttribute("aria-valuenow");
/** Các lệnh âm lượng kèm thời điểm vMix nhận. */
const volumes = async () => {
  const text = await (await fetch(`http://127.0.0.1:${HTTP}/_commands`)).text();
  const lines = text.split("\n").filter((line) => line.includes("Volume"));
  return lines.map((line) => {
    const [, at, command] = /^(\d+) Function=(.*)$/.exec(line);
    return { at: Number(at), command: command.replaceAll(KEY, "#") };
  });
};
const last = async () => (await volumes()).at(-1)?.command;

before(async () => {
  await h.startSim("--push-port", PUSH, "--inputs", 60);
  await h.startApp();
  page = h.page;
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
  await until(async () => (await invoke("connection")).liveTally, true);
});
after(h.stopAll);

test("mở bảng Mixer: có Master, bus đang dùng và mọi input có tiếng", async () => {
  const reads = async () => Number(/(\d+) GET \/api\/$/m.exec(await h.requests())[1]);
  const quiet = await reads();
  await page.waitForTimeout(600);
  assert.ok((await reads()) - quiet <= 1, "bảng đóng thì không đọc đồng hồ mức");

  await button("Mixer").click();
  await until(() => mixer().locator('[data-section="buses"] .strip-name').allInnerTexts(), ["Master", "Bus A", "Bus B"]);
  const vmix = (await invoke("connection")).vmix;
  const sounding = vmix.inputs.filter((input) => input.volume !== null).length;
  await until(() => mixer().locator('[data-section="inputs"] .strip').count(), sounding);
  assert.equal(await strip("Logo chương trình.png").count(), 0, "ảnh không có tiếng");
  // Kim chạy theo tiếng đang có, và dải im thì đứng ở 0.
  const cover = (name) =>
    strip(name).locator(".meter-cover").first().evaluate((el) => Number(/scaleY\((.*)\)/.exec(el.style.transform)[1]));
  const seen = new Set();
  for (let i = 0; i < 12; i++) {
    seen.add(await cover("Master"));
    await page.waitForTimeout(110);
  }
  assert.ok(seen.size > 4, `kim Master phải động: ${[...seen]}`);
  assert.equal(await cover("Cam 3 · Khách mời"), 1);
  await shot("m1-mixer-toi");
});

test("kéo fader: đi theo tay, gửi thưa, giá trị cuối luôn tới vMix", async () => {
  const thumb = slider("Master");
  const box = await thumb.boundingBox();
  // Mở cả bảng vMix lẫn Mixer ở cửa sổ mặc định thì fader Master vẫn phải kéo được mà không cần cuộn.
  assert.ok(box.y + 100 < (await page.evaluate(() => innerHeight)), `fader Master ở ${box.y}`);
  const x = box.x + box.width / 2;
  // Chạm vào giữa thanh rồi nhấc tay thì mức không nhảy.
  await page.mouse.click(x, box.y + box.height * 0.6);
  await page.waitForTimeout(200);
  assert.equal((await volumes()).length, 0);
  assert.equal(await level("Master"), "100");

  await page.mouse.move(x, box.y + 20);
  await page.mouse.down();
  for (let i = 1; i <= 60; i++) await page.mouse.move(x, box.y + 20 + i);
  await page.mouse.up();
  const shown = await level("Master");
  assert.ok(Number(shown) > 30 && Number(shown) < 65, shown);
  await until(last, `SetMasterVolume&Value=${shown}`);
  const sent = await volumes();
  // Tính cả quãng, vì khoảng cách giữa hai lệnh lúc tới nơi còn tùy máy bận hay không.
  const took = sent.at(-1).at - sent[0].at;
  assert.ok(sent.length <= took / 80 + 2, `${sent.length} lệnh trong ${took} ms`);
  // vMix báo lại đúng mức đó, fader không giật về chỗ cũ.
  await until(async () => (await invoke("connection")).vmix.buses[0].volume, Number(shown));
  await page.waitForTimeout(1500);
  assert.equal(await level("Master"), shown);

  await thumb.focus();
  await page.keyboard.press("ArrowUp");
  await until(last, `SetMasterVolume&Value=${Number(shown) + 1}`);
  await page.keyboard.press("PageDown");
  await until(last, `SetMasterVolume&Value=${Number(shown) - 9}`);
});

// Máy bận thì nhiều lần di chuột tới liền nhau, trước khi giao diện kịp vẽ lại.
const dragAtOnce = (moves) =>
  slider("Master").evaluate((fader, moves) => {
    const y = fader.getBoundingClientRect().top + 60;
    const fire = (type, dy, buttons) =>
      fader.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 1, button: 0, buttons, clientY: y + dy }));
    fire("pointerdown", 0, 1);
    for (const dy of moves) fire("pointermove", dy, 1);
    fire("pointerup", moves.at(-1), 0);
    return new Promise((ok) => queueMicrotask(() => queueMicrotask(() => ok(fader.getAttribute("aria-valuenow")))));
  }, moves);

test("kéo fader lúc máy bận: thả tay là hiện và gửi đúng mức cuối", async () => {
  await h.call("Function=SetMasterVolume&Value=60");
  await until(() => level("Master"), "60");
  const shown = await dragAtOnce([10, 20, 30]);
  assert.ok(Number(shown) < 55, `còn hiện ${shown}`);
  await until(last, `SetMasterVolume&Value=${shown}`);
  await until(async () => (await invoke("connection")).vmix.buses[0].volume, Number(shown));
  await page.waitForTimeout(1500);
  // Kéo đi rồi về đúng chỗ cũ: mức cuối vẫn phải tới vMix.
  assert.equal(await dragAtOnce([40, 20, 0]), shown);
  await page.waitForTimeout(500);
  assert.equal((await invoke("connection")).vmix.buses[0].volume, Number(shown));
});

test("fader trong vMix đổi thì app theo", async () => {
  await h.call(`Function=SetVolume&Input=6&Value=70`);
  await until(() => level("Hình hiệu mở đầu.mp4"), "70");
  await strip("Hình hiệu mở đầu.mp4").getByText("−12 dB").waitFor();
  await h.call(`Function=AudioOff&Input=6`);
  await strip("Hình hiệu mở đầu.mp4").getByText("Mute", { exact: true }).waitFor();
  await h.call(`Function=AudioOn&Input=6`);
});

test("tắt rồi bật trả đúng mức cũ", async () => {
  const name = "Hình hiệu mở đầu.mp4";
  await button(`Tắt tiếng ${name}`).click();
  await until(last, "SetVolumeFade&Input=#06&Value=0,300");
  await until(() => level(name), "0");
  await strip(name).getByText("Đang tắt").waitFor();
  await shot("m2-dang-tat");
  await button(`Bật lại tiếng ${name}`).click();
  await until(last, "SetVolumeFade&Input=#06&Value=70,300");
  await until(() => level(name), "70");
  // Dải ở 0 sẵn thì app không đoán mức: không gửi gì.
  await h.call("Function=SetVolume&Input=7&Value=0");
  await until(() => level("Phóng sự · Bóng đá trẻ.mp4"), "0");
});

test("nhóm âm lượng: tạo, kéo chung giữ cân bằng, ghim, hoàn tác", async () => {
  await button("Thêm nhóm", mixer()).isDisabled().then((off) => assert.ok(off, "chưa mở kế hoạch"));
  await invoke("create_plan", { name: "Tọa đàm", date: "2026-12-28" });
  await button("Thêm nhóm", mixer()).click();
  await dialog().getByLabel("Tên nhóm").fill("Khách mời");
  await dialog().getByRole("checkbox", { name: /Hình hiệu/ }).check();
  await dialog().getByRole("checkbox", { name: /Quảng cáo giữa giờ/ }).check();
  await dialog().getByRole("checkbox", { name: /Phóng viên/ }).check();
  await shot("m3-tao-nhom");
  await button("Lưu", dialog()).click();
  await strip("Khách mời").getByText("2/3 có tiếng").waitFor();
  assert.equal(await level("Khách mời"), "100");

  await slider("Khách mời").focus();
  for (let i = 0; i < 5; i++) await page.keyboard.press("PageDown");
  await until(() => level("Quảng cáo giữa giờ"), "50");
  await until(() => level("Hình hiệu mở đầu.mp4"), "35");
  await button("Ghim Khách mời lên đầu").click();
  await until(() => mixer().locator('[data-section="pinned"] .strip-name').allInnerTexts(), ["Khách mời"]);
  assert.equal(await mixer().locator('[data-section="groups"]').count(), 0);
  await button("Tắt tiếng Khách mời").click();
  await until(() => level("Quảng cáo giữa giờ"), "0");
  await button("Bật lại tiếng Khách mời").click();
  await until(() => level("Hình hiệu mở đầu.mp4"), "35");
  await until(() => level("Quảng cáo giữa giờ"), "50");
  await shot("m4-nhom-da-ghim");

  await button("Bỏ ghim Khách mời").click();
  await button("Sửa nhóm Khách mời").click();
  await dialog().getByLabel("Thời gian fade khi tắt và bật (ms)").fill("0");
  await button("Lưu", dialog()).click();
  const setup = async () => (await invoke("plan")).plan.mixer;
  await until(async () => (await setup()).fadeMs, 0);
  assert.deepEqual((await setup()).groups[0].members.map((m) => m.number), [6, 8, 5]);
  await invoke("undo");
  await until(async () => (await setup()).fadeMs, 300);
});

test("giao diện sáng, và mất kết nối thì khóa mọi fader", async () => {
  await button("Chuyển sang giao diện sáng").click();
  await shot("m5-mixer-sang");
  await h.stopSim();
  await page.getByText("Chưa kết nối vMix nên chưa điều khiển được.").waitFor({ timeout: 12000 });
  assert.equal(await slider("Master").getAttribute("aria-disabled"), "true");
  assert.equal(await page.locator(".toast").count(), 0);
});
