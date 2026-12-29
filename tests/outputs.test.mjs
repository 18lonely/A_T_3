// Đầu ra trên EXE thật: REC, STREAM, FTB, chọn nguồn và chống bấm nhầm, chỉ với vMix giả lập.
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { harness, until } from "./app.mjs";

const HTTP = 19288;
const PUSH = 19289;
const h = harness({ http: HTTP, cdp: 20533, push: PUSH });
const { shot } = h;
const KEY = "5e1f0000-0000-4000-8000-0000000000";
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const invoke = (command, args) =>
  page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const outputs = () => page.getByRole("region", { name: "Đầu ra", exact: true });
const on = (label) => outputs().getByRole("button", { name: new RegExp(`^${label}: `) });
const commands = async () => {
  const text = await (await fetch(`http://127.0.0.1:${HTTP}/_commands`)).text();
  const lines = text.split("\n").filter((line) => line && !line.includes("SnapshotInput"));
  return lines.map((line) => line.replace(/^\d+ Function=/, "").replaceAll(KEY, "#"));
};
/** Bấm hai lần có chủ ý, cách nhau đủ lâu để không phải là bấm đúp. */
const confirm = async (label, action) => {
  await on(label).click();
  await button(action).waitFor();
  await page.waitForTimeout(450);
  await button(action).click();
};

before(async () => {
  await h.startSim("--push-port", PUSH);
  await h.startApp();
  page = h.page;
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
  await until(async () => (await invoke("connection")).liveTally, true);
  await button("Mixer").click();
  await outputs().waitFor();
});
after(h.stopAll);

test("bấm một lần hoặc bấm đúp thì chưa ghi, chưa phát, chưa che hình", async () => {
  await on("REC").click();
  await button("Bắt đầu ghi hình").getByText("Bấm lần nữa").waitFor();
  await shot("o1-hoi-lai");
  await on("STREAM").dblclick();
  await on("FTB").dblclick();
  // Để yên thì tự thôi hỏi.
  await until(async () => page.locator('.switch[data-armed="true"]').count(), 0);
  assert.deepEqual(await commands(), []);
  await on("FTB").focus();
  await page.keyboard.down("Enter");
  for (let i = 0; i < 5; i++) await page.keyboard.down("Enter");
  await page.keyboard.up("Enter");
  await page.waitForTimeout(500);
  assert.deepEqual(await commands(), [], "giữ Enter không phải là bấm hai lần");
});

test("REC, STREAM từng luồng, FTB: bật tắt được và theo trạng thái thật", async () => {
  await page.waitForTimeout(3000);
  await confirm("REC", "Bắt đầu ghi hình");
  await outputs().getByRole("button", { name: "REC: Đang ghi" }).waitFor();
  await confirm("STREAM 2", "Bắt đầu phát trực tiếp luồng 2");
  await outputs().getByRole("button", { name: "STREAM 2: Đang phát" }).waitFor();
  await outputs().getByRole("button", { name: "STREAM: Đang phát" }).waitFor();
  assert.equal(await on("STREAM 1").getAttribute("aria-pressed"), "false");
  await confirm("FTB", "Che hình bằng màu đen");
  await outputs().getByRole("button", { name: "FTB: Đang che đen" }).waitFor();
  assert.deepEqual(await commands(), ["StartRecording", "StartStreaming&Value=1", "FadeToBlack"]);
  await shot("o2-dang-bat-toi");

  // Bật tắt thẳng trong vMix thì nút theo ngay.
  await h.call("Function=StopRecording");
  await outputs().getByRole("button", { name: "REC: Đang tắt" }).waitFor();
  await h.call("Function=StartExternal");
  await outputs().getByRole("button", { name: "EXT: Đang bật" }).waitFor();
  await confirm("FTB", "Bỏ màu đen, hiện lại hình");
  await outputs().getByRole("button", { name: "FTB: Đang tắt" }).waitFor();
  await confirm("STREAM", "Dừng phát trực tiếp mọi luồng");
  await outputs().getByRole("button", { name: "STREAM 2: Đang tắt" }).waitFor();
});

test("đang hỏi lại mà trạng thái đổi ở nơi khác thì thôi hỏi", async () => {
  await on("REC").click();
  await button("Bắt đầu ghi hình").waitFor();
  await h.call("Function=StartRecording");
  await outputs().getByRole("button", { name: "REC: Đang ghi" }).waitFor();
  assert.equal(await page.locator('.switch[data-armed="true"]').count(), 0, "bấm tiếp không được thành dừng ghi");
  await h.call("Function=StopRecording");
});

test("chọn nguồn: phải bấm Đổi mới gửi, và hiện đúng nguồn vMix đang dùng", async () => {
  const before = (await commands()).length;
  await button("Nguồn của các đầu ra").click();
  const two = page.getByLabel("Nguồn của Output 2");
  assert.equal(await two.inputValue(), "program");
  await two.selectOption({ label: "MultiView" });
  await page.waitForTimeout(300);
  assert.equal((await commands()).length, before, "chọn chưa phải là đổi");
  await button("Đổi nguồn Output 2").click();
  await until(async () => (await commands()).slice(before), ["SetOutput2&Value=MultiView"]);
  await page.getByLabel("Nguồn của Fullscreen 1").selectOption({ label: "2. Cam 2 · Dẫn chương trình" });
  await button("Đổi nguồn Fullscreen 1").click();
  await until(async () => (await commands()).at(-1), "SetOutputFullscreen&Input=#02&Value=Input");
  await until(() => page.getByLabel("Nguồn của Fullscreen 1").inputValue(), `input:${KEY}02`);
  // Đổi trong vMix thì ô chọn theo, chậm nhất 5 giây vì vMix không đẩy sự kiện này.
  await h.call("Function=SetOutput3&Value=Mix&Mix=4");
  await page.waitForFunction(() => document.querySelector('[aria-label="Nguồn của Output 3"]').value === "mix:4", null, { timeout: 6500 });
  await page.getByText("Luôn là Program").waitFor();
  await button("Chuyển sang giao diện sáng").click();
  await h.call("Function=StartRecording");
  await h.call("Function=StartMultiCorder");
  await outputs().getByRole("button", { name: "MULTICORDER: Đang ghi" }).waitFor();
  await shot("o3-nguon-sang");
});
