// Đầu ra tally trong Cài đặt, trên EXE thật, với máy nhận giả lập và vMix giả lập trên 127.0.0.1.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";

const HTTP = 19688;
const PUSH = 19689;
const h = harness({ http: HTTP, cdp: 20933, push: PUSH });
const { shot } = h;
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.locator("dialog[open]").last();
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const texts = async (device) => (await h.seen(device)).map((packet) => packet.text);
const row = (name) => dialog().locator(".tally-rules > li", { hasText: name });

before(async () => {
  await h.startDevices(19700);
  await h.startSim("--push-port", PUSH);
  await h.startApp();
  page = h.page;
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
  await until(async () => (await invoke("connection")).liveTally, true);
  await button("Cài đặt").click();
  await dialog().getByRole("tab", { name: "Đầu ra tally" }).click();
});
after(h.stopAll);

async function addRule(input, protocol, fill = async () => {}) {
  await button("Thêm quy tắc", dialog()).click();
  await dialog().getByLabel("Input", { exact: true }).selectOption({ label: input });
  await dialog().getByLabel("Giao thức").selectOption(protocol);
  if (protocol !== "http") await dialog().getByLabel("Địa chỉ IP").fill("127.0.0.1");
  await fill(dialog());
  await button("Lưu quy tắc", dialog()).click();
  await button("Thêm quy tắc", dialog()).waitFor();
}

test("thêm quy tắc và thử bật tắt khi công tắc chung còn tắt", async () => {
  await dialog().getByText("Chưa có quy tắc nào.").waitFor();
  await addRule("3. Cam 3 · Khách mời", "udp", async (form) => {
    await form.getByLabel("Cổng").fill(String(h.ports["tally-udp"]));
    await button("Cả hai", form).click();
    await form.getByLabel("Nội dung khi sáng").fill("CAM{input}:{state}:{tally}");
    await form.getByLabel("Nội dung khi tắt").fill("CAM{input}:{state}:{tally}");
    await shot("t1-sua-quy-tac");
  });
  await button("Thử bật Cam 3 · Khách mời", dialog()).click();
  await dialog().getByText("Đã gửi. Giao thức này không có trả lời").waitFor();
  await button("Thử tắt Cam 3 · Khách mời", dialog()).click();
  await until(() => texts("tally-udp"), ["CAM3:program:1", "CAM3:off:0"]);
  // Công tắc chung còn tắt: cắt hình thật thì không gửi gì.
  await h.call("Function=Cut&Input=3");
  await page.waitForTimeout(300);
  assert.equal((await texts("tally-udp")).length, 2);
  await h.call("Function=Cut&Input=1");
  await h.call("Function=Cut&Input=2");
});

test("bật lên thì mỗi thay đổi gửi đúng một lần, đúng thứ tự, đủ giao thức", async () => {
  await addRule("2. Cam 2 · Dẫn chương trình", "tsl", async (form) => {
    await form.getByLabel("Cổng").fill(String(h.ports["tally-udp"]));
    await form.getByLabel("Địa chỉ màn hình").fill("5");
    await form.getByLabel("Nhãn").fill("Đạo diễn");
  });
  await addRule("3. Cam 3 · Khách mời", "http", async (form) => {
    for (const label of ["Địa chỉ gọi khi sáng", "Địa chỉ gọi khi tắt"]) {
      await form.getByLabel(label).fill(`http://127.0.0.1:${h.ports.web}/den?input={input}&state={state}`);
    }
  });
  const before = (await texts("tally-udp")).length;
  await dialog().getByLabel("Bật đầu ra tally").check();
  // Input 2 đang ở Program. TSL gửi nhãn ngay: địa chỉ 5, tally 1, sáng tối đa, bỏ dấu tiếng Việt.
  await until(async () => (await h.seen("tally-udp")).slice(before).map((p) => p.hex), ["85 31 44 61 6F 20 64 69 65 6E 20 20 20 20 20 20 20 20"]);
  await h.call("Function=Cut&Input=3");
  await row("Cam 3").first().locator('.tag[data-tally="program"]').waitFor();
  await h.call("Function=Cut&Input=1");
  await h.call("Function=Cut&Input=2");
  const cam3 = async () => (await texts("tally-udp")).slice(before).filter((text) => text.startsWith("CAM"));
  await until(cam3, ["CAM3:program:1", "CAM3:preview:1", "CAM3:off:0"]);
  // Quy tắc web chỉ theo Program, nên lúc sang Preview là tắt.
  await until(() => texts("tally-http"), ["GET /den?input=3&state=program", "GET /den?input=3&state=off"]);
  await page.waitForTimeout(300);
  assert.equal((await cam3()).length, 3, "không có gói thừa");
  await shot("t2-danh-sach-toi");
});

test("đích hỏng hoặc bị khóa được đánh dấu trên chính quy tắc đó, quy tắc khác vẫn chạy", async () => {
  await addRule("1. Cam 1 · Toàn cảnh", "tcp", async (form) => {
    // Cổng này không có ai nghe.
    await form.getByLabel("Cổng").fill("19799");
  });
  await addRule("4. NDI · Máy trình chiếu", "udp", async (form) => {
    await form.getByLabel("Địa chỉ IP").fill("192.0.2.7");
  });
  await addRule("5. Phóng viên tại Đà Nẵng", "osc", async (form) => {
    await form.getByLabel("Nội dung khi sáng").fill("tally 1");
  });
  await row("NDI").getByText("chỉ gửi tới thiết bị giả lập trên chính máy này (127.0.0.1)").waitFor();
  await row("Phóng viên").getByText("phải bắt đầu bằng một địa chỉ như /tally/1").waitFor();
  assert.equal(await button("Thử bật Phóng viên tại Đà Nẵng", dialog()).isDisabled(), true);
  const before = (await texts("tally-udp")).length;
  await h.call("Function=Cut&Input=1");
  await row("Cam 1").getByText("Không nối được tới thiết bị").waitFor();
  await h.call("Function=Cut&Input=3");
  await until(async () => (await texts("tally-udp")).slice(before).filter((text) => text.startsWith("CAM")), ["CAM3:program:1"]);
  await shot("t3-danh-dau-loi");
});

test("sửa, nhân bản, xóa, và lưu trong tally.json; giao diện sáng", async () => {
  await button("Nhân bản quy tắc của NDI · Máy trình chiếu", dialog()).click();
  await button("Lưu quy tắc", dialog()).click();
  await until(() => row("NDI").count(), 2);
  for (const name of ["NDI · Máy trình chiếu", "NDI · Máy trình chiếu", "Phóng viên tại Đà Nẵng"]) {
    await button(`Xóa quy tắc của ${name}`, dialog()).first().click();
    await button("Bấm lần nữa để xóa", dialog()).or(dialog().locator("button.armed")).first().click();
  }
  await until(() => dialog().locator(".tally-rules > li").count(), 4);
  await button("Sửa quy tắc của Cam 2 · Dẫn chương trình", dialog()).click();
  await dialog().getByLabel("Nhắc lại trạng thái mỗi 2 giây").check();
  await button("Lưu quy tắc", dialog()).click();
  const saved = () => JSON.parse(readFileSync(join(h.folder, "tally.json"), "utf8"));
  await until(() => saved().rules.map((rule) => rule.protocol), ["udp", "tsl", "http", "tcp"]);
  // Danh sách giao thức đã đúng từ trước khi sửa, nên phải chờ chính thứ vừa sửa.
  await until(() => saved().rules[1].repeat, true);
  const tsl = async () => (await h.seen("tally-udp")).filter((p) => p.hex.startsWith("85")).length;
  const before = await tsl();
  await page.waitForTimeout(4300);
  assert.ok((await tsl()) - before >= 2, "phải nhắc lại mỗi 2 giây");
  await dialog().getByRole("tab", { name: "Chung" }).click();
  await button("Sáng", dialog()).click();
  await dialog().getByRole("tab", { name: "Đầu ra tally" }).click();
  await shot("t4-danh-sach-sang");
});

test("Mock Mode tắt đèn rồi không gửi gì, thoát app cũng tắt đèn", async () => {
  await h.call("Function=Cut&Input=3");
  await until(async () => (await texts("tally-udp")).findLast((text) => text.startsWith("CAM")), "CAM3:program:1");
  const file = join(h.folder, "thu.rmmock");
  await invoke("save_mock", { path: file });
  await invoke("load_mock", { path: file });
  const all = async () => (await Promise.all(["tally-udp", "tally-tcp", "tally-http"].map(texts))).flat();
  await until(async () => (await texts("tally-udp")).findLast((text) => text.startsWith("CAM")), "CAM3:off:0");
  const before = (await all()).length;
  const rule = (await invoke("tally")).setup.rules[0].id;
  await assert.rejects(invoke("test_tally", { id: rule, on: true }));
  await page.waitForTimeout(2500);
  assert.equal((await all()).length, before, "Mock Mode vẫn gửi gói tin");
  await invoke("go_live");
  await until(async () => (await texts("tally-udp")).findLast((text) => text.startsWith("CAM")), "CAM3:program:1");
  const exited = new Promise((ok) => h.app.once("exit", ok));
  await invoke("quit").catch(() => {});
  await exited;
  await until(async () => (await texts("tally-udp")).findLast((text) => text.startsWith("CAM")), "CAM3:off:0");
});
