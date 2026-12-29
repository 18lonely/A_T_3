// Bảng tỷ số và ticker: màn trong app, trang SCORE và TICKER ở cỡ điện thoại và iPad, title của
// vMix giả lập, và bốn kiểu đồ họa mở như một Browser input. Tất cả qua 127.0.0.1.
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";
import { harness, until } from "./app.mjs";

const HTTP = 19888;
const PUSH = 19889;
const WEB = 19890;
const PIN = "482913";
const h = harness({ http: HTTP, cdp: 21133, push: PUSH });
const { shot } = h;
const PHONE = { width: 390, height: 844 };
const SIZES = {
  "dien-thoai": PHONE,
  "dien-thoai-nho": { width: 360, height: 640 },
  "ipad-ngang": { width: 1180, height: 820 },
  "ipad-doc": { width: 820, height: 1180 },
  "mini-doc": { width: 768, height: 1024 },
};
const NASTY = `</script><img src=x onerror=window.hacked=1> "A" & 'B'`;
let page;
let browser;
let phone;
let ipad;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const invoke = (command, args) => page.evaluate(([command, args]) => window.__TAURI_INTERNALS__.invoke(command, args), [command, args]);
const snap = async (tablet, name) => process.env.SHOTS && tablet.screenshot({ path: join(process.env.SHOTS, `${name}.png`) });
const score = async () => (await invoke("score")).game.score;
const order = (order) => invoke("score_order", { order });
const add = (side, value = 1) => order({ cmd: "add", side, value });
const sport = (sport) => invoke("score_edit", { edit: { type: "sport", sport } });
const team = (side, part) => invoke("score_edit", { edit: { type: "team", side, name: null, code: null, color: null, ...part } });
const fields = async (input) => {
  const text = await (await fetch(`http://127.0.0.1:${HTTP}/_fields?Input=${input}`)).text();
  return Object.fromEntries(text.split("\n").filter(Boolean).map((line) => [line.slice(0, line.indexOf("=")), line.slice(line.indexOf("=") + 1)]));
};
const field = async (input, name) => (await fields(input))[name];

async function openTablet(viewport) {
  const context = await browser.newContext({ viewport, hasTouch: true, isMobile: true, deviceScaleFactor: 2 });
  const tablet = await context.newPage();
  tablet.setDefaultTimeout(6000);
  await tablet.goto(`http://127.0.0.1:${WEB}/`);
  for (const digit of PIN) await button(digit, tablet).tap();
  await button("Vào", tablet).tap();
  await tablet.locator('.tablet[data-link="live"]').waitFor();
  return tablet;
}
const open = (tablet, name) => tablet.locator(".pages").getByRole("button", { name, exact: true }).tap();
const tab = (tablet, name) => button(name, tablet.locator(".score-page > .segmented")).tap();

before(async () => {
  browser = await chromium.launch({ channel: "msedge" });
  await h.startSim("--push-port", PUSH);
  await h.startApp();
  page = h.page;
  await page.getByLabel("Địa chỉ máy vMix").fill(`127.0.0.1:${HTTP}`);
  await button("Kết nối").click();
  await page.locator('.chip[data-phase="connected"]').waitFor();
  assert.equal(await invoke("set_web_pin", { pin: PIN }), true);
  await invoke("set_web", { settings: { enabled: true, lan: false, port: WEB } });
  phone = await openTablet(PHONE);
  ipad = await openTablet(SIZES["ipad-ngang"]);
});
after(async () => {
  await browser?.close();
  await h.stopAll();
});

test("màn trong app: chọn môn, đặt đội, bấm điểm, hoàn tác nói rõ sắp lùi cái gì", async () => {
  await button("Bảng tỷ số và ticker").click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("tab", { name: "Đội và môn" }).click();
  await dialog.getByRole("combobox", { name: "Môn" }).selectOption({ label: "Bóng rổ" });
  await dialog.getByLabel("Tên đội · Đội nhà").fill("Sông Lam");
  await dialog.getByLabel("Viết tắt · Đội nhà").fill("SLA");
  await dialog.getByLabel("Tên đội · Đội khách").fill("Đồng Tháp");
  await dialog.getByLabel("Viết tắt · Đội khách").fill("DTH");
  await dialog.getByLabel("Viết tắt · Đội khách").press("Enter");
  await until(async () => (await invoke("score")).teams.map((t) => `${t.name}/${t.code}`), ["Sông Lam/SLA", "Đồng Tháp/DTH"]);
  await shot("s1-doi-va-mon");
  // Sửa hai ô luật liền nhau: ô sau không được trả ô trước về giá trị cũ.
  await dialog.getByLabel("Số lần hội ý").fill("4");
  await dialog.getByLabel("Bị phạt từ lỗi thứ").fill("6");
  await until(async () => {
    const { timeouts, foulLimit } = (await invoke("score")).rules;
    return [timeouts, foulLimit];
  }, [4, 6]);
  await button("Mặc định", dialog).click();

  await dialog.getByRole("tab", { name: "Điều khiển" }).click();
  await button("Cộng 3 cho SLA", dialog).click();
  await button("Cộng 2 cho DTH", dialog).click();
  await until(score, [3, 2]);
  await dialog.locator(".score-actions").getByText("DTH +2").waitFor();
  await button("Thêm Lỗi cho DTH", dialog).click();
  await shot("s2-dieu-khien");
  await dialog.locator(".score-actions button", { hasText: "Hoàn tác" }).click();
  await until(async () => (await invoke("score")).game.fouls, [0, 0]);
  // Đồng hồ: chạm để đặt.
  await dialog.locator(".score-time").click();
  await dialog.getByLabel("Đặt đồng hồ, phút và giây").fill("7:30");
  await button("Đặt", dialog).click();
  await dialog.locator(".score-time", { hasText: "07:30" }).waitFor();
  await button("Bớt 1 phút", dialog).click();
  await button("Thêm 1 giây", dialog).click();
  await dialog.locator(".score-time", { hasText: "06:31" }).waitFor();
  await button("Đóng", dialog.locator("footer")).click();
});

test("bấm nhanh hơn lúc vẽ lại, và hai máy cùng bấm: không lần nào bị mất", async () => {
  await order({ cmd: "new" });
  await sport("handball");
  await open(phone, "SCORE");
  await open(ipad, "SCORE");
  const plus = (tablet) => button("Cộng 1 cho SLA", tablet);
  await plus(phone).waitFor();
  await plus(ipad).waitFor();
  // Hai cú chạm trong cùng một khung hình: React chưa kịp vẽ lại giữa hai lần.
  const burst = (tablet, times) => plus(tablet).evaluate((el, times) => { for (let i = 0; i < times; i++) el.click(); }, times);
  await burst(phone, 2);
  await until(score, [2, 0]);
  await Promise.all([burst(phone, 5), burst(ipad, 5)]);
  await until(score, [12, 0]);
  for (const tablet of [phone, ipad]) await tablet.locator('.score-team[data-side="home"] strong', { hasText: /^12$/ }).waitFor();
  // Bớt điểm và hoàn tác cũng vậy.
  await button("Bớt 1 của SLA", phone).evaluate((el) => { el.click(); el.click(); });
  await until(score, [10, 0]);
  await ipad.locator(".score-actions button", { hasText: "Hoàn tác" }).evaluate((el) => { el.click(); el.click(); });
  await until(score, [12, 0]);
});

test("đồng hồ chạy trên điện thoại, iPad và app khớp nhau", async () => {
  await sport("basketball");
  await button("Chạy đồng hồ", phone).tap();
  await button("Dừng đồng hồ", ipad).waitFor();
  await phone.waitForTimeout(1300);
  const read = (tablet) => tablet.locator(".score-time").textContent();
  const seconds = (text) => text.split(":").reduce((sum, part) => sum * 60 + Number(part), 0);
  const apart = [];
  for (let i = 0; i < 6; i++) {
    const [a, b, app] = await Promise.all([read(phone), read(ipad), invoke("score")]);
    const all = [seconds(a), seconds(b), Math.ceil(app.clock.shownMs / 1000)];
    apart.push(Math.max(...all) - Math.min(...all));
    await phone.waitForTimeout(170);
  }
  assert.ok(Math.max(...apart) <= 1 && apart.filter((d) => d === 0).length >= 3, apart.join());
  await button("Dừng đồng hồ", ipad).tap();
  await until(async () => (await invoke("score")).clock.running, false);
});

test("set xong thì chờ, bấm trùng điểm cuối không rơi vào set sau, hoàn tác về lại set cũ", async () => {
  await sport("volleyball");
  for (let i = 0; i < 24; i++) await add("home");
  await button("Cộng 1 cho SLA", phone).evaluate((el) => { el.click(); el.click(); });
  await phone.getByText("Set hoặc hiệp này vừa xong.", { exact: false }).waitFor();
  await until(async () => (await invoke("score")).game.sets, [1, 0]);
  await until(score, [25, 0]);
  await snap(phone, "s3-het-set");
  await phone.locator(".toast button").tap();
  await button("Sang set kế", phone).tap();
  await until(score, [0, 0]);
  const undo = phone.locator(".score-actions button", { hasText: "Hoàn tác" });
  await undo.tap();
  await until(score, [25, 0]);
  await undo.tap();
  await until(async () => [(await invoke("score")).game.sets, await score()], [[0, 0], [24, 0]]);
});

test("title vMix: thêm, tự ánh xạ, chỉ gửi phần đổi, trường sai thì báo ngay", async () => {
  await sport("handball");
  await tab(ipad, "Title vMix");
  await ipad.getByLabel("Thêm title…").selectOption({ label: "15 · Bảng tỷ số" });
  await until(() => field(15, "HomeName.Text"), "Sông Lam");
  await until(() => field(15, "HomeColor.Fill.Color"), "#2563eb");
  await add("away");
  await until(() => field(15, "AwayScore.Text"), "1");
  assert.equal(await ipad.getByLabel("Điểm đội khách").inputValue(), "AwayScore.Text");
  await snap(ipad, "s4-title");
  // Tên có thẻ và dấu đặc biệt tới title nguyên vẹn.
  const wanted = `A & B <i>"50%"</i> + 'x'`;
  await team("away", { name: wanted });
  await until(() => field(15, "AwayName.Text"), wanted);
  // Trường vMix không có: tự gõ tên, báo lỗi ngay trên title đó, các trường khác vẫn chạy.
  await ipad.getByLabel("Trạng thái", { exact: true }).selectOption({ label: "Tự gõ tên trường…" });
  await ipad.getByLabel("Trạng thái", { exact: true }).fill("Sai.Text");
  await ipad.getByLabel("Trạng thái", { exact: true }).press("Enter");
  await ipad.locator(".score-title .warn", { hasText: "Sai.Text" }).waitFor();
  await add("away");
  await until(() => field(15, "AwayScore.Text"), "2");
  await ipad.getByLabel("Trạng thái", { exact: true }).selectOption({ label: "Không gửi" });
  await add("away");
  await ipad.locator(".score-title .warn").waitFor({ state: "detached" });
  await button("Gửi lại tới vMix", ipad).tap();
  await team("away", { name: "Đồng Tháp" });
  await until(() => field(15, "AwayName.Text"), "Đồng Tháp");
});

test("ticker: thêm, sửa, dời, tắt, xóa từ điện thoại, tỷ số ở đầu tự đổi theo, title và RSS đúng", async () => {
  await open(phone, "TICKER");
  const input = phone.getByLabel("Tin mới");
  for (const text of ["Mưa lớn ở miền Trung", NASTY, "Tin thứ ba"]) {
    await input.fill(text);
    await button("Thêm tin", phone).tap();
    await phone.locator(".ticker-list li", { hasText: text }).waitFor();
    await until(() => input.inputValue(), "");
  }
  assert.equal(await phone.evaluate(() => window.hacked), undefined);
  await phone.getByLabel("Tỷ số ở đầu").tap();
  const lines = async () => (await invoke("ticker")).lines;
  await until(async () => (await lines())[0], "Sông Lam 0–3 Đồng Tháp · Hiệp 1");
  await add("home");
  await until(async () => (await lines())[0], "Sông Lam 1–3 Đồng Tháp · Hiệp 1");
  // Hai lần bấm trong cùng một khung hình là lên hai chỗ.
  await button("Đưa lên: Tin thứ ba", phone).evaluate((el) => { el.click(); el.click(); });
  await until(async () => (await lines())[1], "Tin thứ ba");
  await button("Sửa: Tin thứ ba", phone).tap();
  await phone.getByLabel("Nội dung tin").fill("Tin đã sửa");
  await button("Lưu tin", phone).tap();
  await until(async () => (await lines())[1], "Tin đã sửa");
  await phone.getByLabel("Chạy tin: Mưa lớn ở miền Trung").tap();
  await until(async () => (await lines()).length, 3);
  await phone.getByLabel("Thêm title…").selectOption({ label: "16 · Tin chạy chân trang" });
  await until(async () => (await field(16, "Message.Text")).startsWith("Sông Lam 1–3 Đồng Tháp · Hiệp 1   •   Tin đã sửa"), true);
  await phone.evaluate(() => document.querySelector(".page").scrollTo(0, 0));
  await snap(phone, "s5-ticker");
  const feed = await (await fetch(`http://127.0.0.1:${WEB}/ticker/feed.rss`)).text();
  const read = await phone.evaluate((xml) => {
    const doc = new DOMParser().parseFromString(xml, "application/xml");
    return doc.querySelector("parsererror") ? "hỏng" : [...doc.querySelectorAll("item > title")].map((el) => el.textContent);
  }, feed);
  assert.deepEqual(read, await lines());
  assert.deepEqual((await (await fetch(`http://127.0.0.1:${WEB}/ticker/data`)).json()).map((row) => row.text), await lines());
  await button("Xóa: Tin đã sửa", phone).tap();
  await button("Bấm lần nữa để xóa", phone).tap();
  await until(async () => (await lines()).length, 2);
});

test("mọi vùng chạm đủ lớn, không tràn ngang: điện thoại và iPad, tối và sáng", async () => {
  await invoke("score_edit", { edit: { type: "sport", sport: "basketball" } });
  const small = (tablet) =>
    tablet.evaluate(() => {
      const seen = [...document.querySelectorAll('button, select, input')].filter((el) => el.checkVisibility());
      return seen
        .map((el) => [el.getAttribute("aria-label") || el.textContent.slice(0, 30), el.getBoundingClientRect()])
        .filter(([, box]) => box.width < 43.5 || box.height < 43.5)
        .map(([name, box]) => `${name} ${Math.round(box.width)}×${Math.round(box.height)}`);
    });
  const fits = async (where) => {
    assert.deepEqual(await small(phone), [], where);
    const wide = await phone.evaluate(() => {
      const main = document.querySelector(".page");
      return [document.documentElement.scrollWidth - innerWidth, main.scrollWidth - main.clientWidth];
    });
    assert.deepEqual(wide, [0, 0], `${where} tràn ngang`);
    // Chữ trong nút không bị cắt: nút nào cũng đủ chỗ cho chữ của nó.
    const cut = await phone.evaluate(() => [...document.querySelectorAll(".page button, .pages button")].filter((el) => el.checkVisibility() && el.scrollWidth > el.clientWidth + 1).map((el) => el.textContent));
    assert.deepEqual(cut, [], `${where} chữ bị cắt`);
  };
  const toTop = () => phone.evaluate(() => document.querySelector(".page").scrollTo(0, 0));
  for (const [name, size] of Object.entries(SIZES)) {
    await phone.setViewportSize(size);
    await open(phone, "SCORE");
    for (const id of ["Điều khiển", "Đội và môn", "Title vMix", "Đồ họa"]) {
      await tab(phone, id);
      await fits(`${name} ${id}`);
      await toTop();
      if (!name.endsWith("nho")) await snap(phone, `s6-${name}-${id.normalize("NFD").replace(/\p{M}/gu, "").replace(/[đĐ]/g, "d").replaceAll(" ", "-")}`);
    }
    await open(phone, "TICKER");
    await fits(`${name} TICKER`);
    await toTop();
    await snap(phone, `s6-${name}-ticker`);
  }
  // Mỗi cách tính có bộ nút riêng, đều phải vừa điện thoại.
  await phone.setViewportSize(PHONE);
  await open(phone, "SCORE");
  await tab(phone, "Điều khiển");
  for (const id of ["americanFootball", "rugbyUnion", "tennis", "darts", "boxing", "baseball", "pickleball", "football"]) {
    await sport(id);
    await phone.locator(".score-now", { hasText: /./ }).waitFor();
    await until(async () => phone.evaluate(() => document.querySelector(".score-desk")?.dataset.scoring), (await invoke("score")).scoring);
    await phone.waitForTimeout(80);
    await fits(`điện thoại ${id}`);
    await toTop();
    await snap(phone, `s7-${id}`);
  }
  await button("Chuyển sang giao diện sáng", phone).tap();
  await snap(phone, "s8-sang-dieu-khien");
  await tab(phone, "Đội và môn");
  await snap(phone, "s8-sang-doi");
  await open(phone, "TICKER");
  await snap(phone, "s8-sang-ticker");
  await button("Chuyển sang giao diện tối", phone).tap();
});

test("logo: chỉ nhận ảnh thật, chép vào thư mục của app, title nhận đường dẫn bản chép", async () => {
  await sport("handball");
  const edge = await (await browser.newContext()).newPage();
  const png = await edge.evaluate(() => {
    const canvas = Object.assign(document.createElement("canvas"), { width: 900, height: 600 });
    const draw = canvas.getContext("2d");
    draw.fillStyle = "#fde047";
    draw.beginPath();
    draw.arc(450, 300, 260, 0, 7);
    draw.fill();
    return canvas.toDataURL("image/png").split(",")[1];
  });
  const good = join(h.folder, "logo-goc.png");
  const bad = join(h.folder, "khong-phai-anh.png");
  writeFileSync(good, Buffer.from(png, "base64"));
  writeFileSync(bad, "<svg onload=alert(1)/>");
  await button("Bảng tỷ số và ticker").click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("tab", { name: "Đội và môn" }).click();
  await h.pick(bad);
  await button("Chọn logo…", dialog).first().click();
  await page.getByText("Chưa dùng được ảnh này").waitFor();
  await h.pick(good);
  await button("Chọn logo…", dialog).first().click();
  const img = dialog.getByRole("img", { name: "Logo Sông Lam" });
  await img.waitFor();
  await until(() => img.evaluate((el) => [el.naturalWidth, el.naturalHeight]), [512, 341]);
  await until(async () => (await field(15, "HomeLogo.Source")).startsWith(join(h.folder, "logos")), true);
  const answer = await fetch(`http://127.0.0.1:${WEB}/score/logo/home.png`);
  assert.equal(answer.headers.get("content-type"), "image/png");
  await shot("s9-logo");
  await button("Đóng", dialog.locator("footer")).click();
  await edge.context().close();
});

test("bốn kiểu đồ họa: nền trong thật, đủ chữ, không tràn, không chạy mã trong tên đội", async () => {
  // Đúng như Browser input: một trang 1920×1080 không đăng nhập, nền trong.
  const context = await browser.newContext({ viewport: { width: 1920, height: 1080 } });
  const overlay = await context.newPage();
  const problems = [];
  overlay.on("console", (message) => message.type() === "error" && problems.push(message.text()));
  overlay.on("pageerror", (error) => problems.push(String(error)));
  await team("away", { name: NASTY, code: "<b>" });
  const alpha = (buffer) =>
    overlay.evaluate(async (data) => {
      const image = await createImageBitmap(new Blob([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))]));
      const canvas = new OffscreenCanvas(image.width, image.height);
      const draw = canvas.getContext("2d");
      draw.drawImage(image, 0, 0);
      const { data: pixels } = draw.getImageData(0, 0, image.width, image.height);
      let clear = 0;
      let solid = 0;
      for (let i = 3; i < pixels.length; i += 4) {
        if (pixels[i] === 0) clear++;
        else if (pixels[i] > 200) solid++;
      }
      return { clear: clear / (pixels.length / 4), solid: solid / (pixels.length / 4), corner: pixels[3] };
    }, buffer.toString("base64"));
  for (const style of ["bar", "broadcast", "minimal", "table"]) {
    for (const id of ["basketball", "tennis", "volleyball", "baseball", "darts"]) {
      await sport(id);
      if (id === "tennis") for (let i = 0; i < 31; i++) await add(i < 24 ? "home" : "away").catch(() => order({ cmd: "next" }));
      else if (id === "volleyball") {
        for (let i = 0; i < 25; i++) await add("home");
        await order({ cmd: "next" });
        for (let i = 0; i < 11; i++) await add("away");
      } else if (id === "baseball") {
        // Đủ chín inning là bảng rộng nhất.
        for (let i = 0; i < 17; i++) {
          await add(i % 2 ? "home" : "away", 1);
          await order({ cmd: "next" });
        }
      } else if (id === "basketball") {
        for (let i = 0; i < 8; i++) await add("home", 3);
        await order({ cmd: "next" });
        await add("away", 2);
      }
      await overlay.goto(`http://127.0.0.1:${WEB}/score/overlay?style=${style}`);
      await overlay.locator(`.graphic[data-style="${style}"]`).waitFor();
      await overlay.evaluate(() => document.fonts.ready);
      const wanted = (await invoke("score")).points[0];
      const place = style === "table" ? ".g-table" : ".g-score";
      await until(async () => (await overlay.locator(place).first().textContent()).includes(style === "table" ? "Sông Lam" : wanted), true);
      const picture = await overlay.screenshot({ omitBackground: true });
      const seen = await alpha(picture);
      assert.equal(seen.corner, 0, `${style} góc phải trong`);
      assert.ok(seen.clear > 0.6 && seen.solid > 0.004, `${style} ${id} ${JSON.stringify(seen)}`);
      if (process.env.SHOTS) writeFileSync(join(process.env.SHOTS, `g-${style}-${id}.png`), await overlay.screenshot());
      const layout = await overlay.evaluate(() => {
        const inside = [...document.querySelectorAll(".graphic *")].every((el) => {
          const box = el.getBoundingClientRect();
          return box.left >= -1 && box.top >= -1 && box.right <= 1921 && box.bottom <= 1081;
        });
        // Điểm số không bao giờ được cắt.
        const cut = [...document.querySelectorAll(".g-score, .g-sub, .g-table td, time")].filter((el) => el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).display !== "inline").map((el) => el.textContent);
        // Ô điểm có nền riêng thì số cách mép ít nhất 6 px, để 501 không dính sang ô bên.
        for (const el of document.querySelectorAll(".g-bar .g-score, .g-broadcast .g-score")) {
          const range = document.createRange();
          range.selectNodeContents(el);
          const [text, box] = [range.getBoundingClientRect(), el.getBoundingClientRect()];
          if (text.width > 0 && (text.left - box.left < 6 || box.right - text.right < 6)) cut.push(`${el.textContent} dính mép`);
        }
        // Logo và tên không bị đẩy ra sát mép thanh.
        for (const el of document.querySelectorAll('.g-bar .g-team[data-side="home"], .g-broadcast .g-team[data-side="home"]')) {
          const first = el.firstElementChild.getBoundingClientRect();
          if (first.left - el.getBoundingClientRect().left < 12) cut.push("logo sát mép");
        }
        return { inside, cut, font: getComputedStyle(document.querySelector(".graphic")).fontFamily, body: getComputedStyle(document.body).backgroundColor };
      });
      assert.ok(layout.inside, `${style} ${id} ra ngoài khung`);
      assert.deepEqual(layout.cut, [], `${style} ${id}`);
      assert.ok(layout.font.startsWith('"Roboto Variable"'));
      assert.equal(layout.body, "rgba(0, 0, 0, 0)");
    }
  }
  assert.equal(await overlay.evaluate(() => window.hacked), undefined);
  assert.equal(await overlay.locator('.graphic img[src="x"]').count(), 0);
  // Đổi kiểu trong app thì trang không cố định kiểu đổi theo, và điểm mới lên trong một giây.
  await overlay.goto(`http://127.0.0.1:${WEB}/score/overlay`);
  await invoke("score_edit", { edit: { type: "style", style: "minimal" } });
  await overlay.locator('.graphic[data-style="minimal"]').waitFor();
  await sport("football");
  await add("home");
  const pressed = Date.now();
  await overlay.locator('.g-team[data-side="home"] .g-score', { hasText: /^1$/ }).waitFor();
  assert.ok(Date.now() - pressed < 1000);
  // Đồng hồ chạy khớp với app.
  await order({ cmd: "clock", order: "start" });
  await overlay.waitForTimeout(1500);
  const [text, app] = await Promise.all([overlay.locator("time").textContent(), invoke("score")]);
  assert.ok(Math.abs(Number(text.split(":")[1]) - Math.floor(app.clock.shownMs / 1000)) <= 1, text);
  await order({ cmd: "clock", order: "stop" });

  await overlay.goto(`http://127.0.0.1:${WEB}/ticker/overlay`);
  await overlay.locator('.graphic[data-ticker="scroll"]').waitFor();
  const at = () => overlay.locator(".g-track").evaluate((el) => new DOMMatrix(getComputedStyle(el).transform).m41);
  const [one, two] = [await at(), (await overlay.waitForTimeout(400), await at())];
  assert.ok(two < one || two > one + 200, `${one} ${two}`);
  const band = await alpha(await overlay.screenshot({ omitBackground: true }));
  assert.ok(band.corner === 0 && band.clear > 0.9, JSON.stringify(band));
  assert.ok((await overlay.locator(".g-track").textContent()).includes(NASTY));
  if (process.env.SHOTS) writeFileSync(join(process.env.SHOTS, "g-ticker-chay.png"), await overlay.screenshot());
  await invoke("ticker_order", { order: { cmd: "mode", mode: "flip" } });
  await invoke("ticker_order", { order: { cmd: "seconds", seconds: 2 } });
  await overlay.locator('.graphic[data-ticker="flip"]').waitFor();
  const shown = new Set();
  for (let i = 0; i < 25; i++) {
    shown.add(await overlay.locator(".g-flip").textContent());
    await overlay.waitForTimeout(180);
  }
  assert.equal(shown.size, 2, [...shown].join(" | "));
  if (process.env.SHOTS) writeFileSync(join(process.env.SHOTS, "g-ticker-lat.png"), await overlay.screenshot());
  assert.deepEqual(problems, []);
  await context.close();
});

test("màn đồ họa trong app, giao diện sáng", async () => {
  await team("away", { name: "Đồng Tháp", code: "DTH" });
  await invoke("score_edit", { edit: { type: "style", style: "broadcast" } });
  await button("Bảng tỷ số và ticker").click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("tab", { name: "Đồ họa" }).click();
  await dialog.getByText(`http://127.0.0.1:${WEB}/score/overlay`).waitFor();
  await shot("s10-do-hoa");
  await dialog.getByRole("tab", { name: "Title vMix" }).click();
  await shot("s10-title");
  await dialog.getByRole("tab", { name: "Ticker" }).click();
  await shot("s10-ticker");
  await button("Đóng", dialog.locator("footer")).click();
  await button("Chuyển sang giao diện sáng").click();
  await button("Bảng tỷ số và ticker").click();
  await dialog.getByRole("tab", { name: "Điều khiển" }).click();
  await shot("s11-sang-dieu-khien");
  await dialog.getByRole("tab", { name: "Đồ họa" }).click();
  await shot("s11-sang-do-hoa");
  await button("Đóng", dialog.locator("footer")).click();
  await button("Chuyển sang giao diện tối").click();
});

test("tắt ngang app giữa trận: mở lại vẫn đúng tỷ số, đồng hồ đang chạy và ticker", async () => {
  await sport("basketball");
  await order({ cmd: "new" });
  await add("home", 3);
  await order({ cmd: "clockSet", ms: 300_000 });
  await order({ cmd: "clock", order: "start" });
  await until(() => JSON.parse(readFileSync(join(h.folder, "score.json"), "utf8")).game.clock.since !== null, true);
  const before = await invoke("score");
  const lines = (await invoke("ticker")).lines;
  const at = Date.now();
  await h.killApp();
  await h.startApp();
  page = h.page;
  await page.locator('.chip[data-phase="connected"]').waitFor();
  const now = await invoke("score");
  assert.deepEqual([now.game.score, now.sport, now.clock.running], [[3, 0], "basketball", true]);
  const passed = before.clock.shownMs - now.clock.shownMs;
  assert.ok(Math.abs(passed - (Date.now() - at)) < 1500, `${passed} so với ${Date.now() - at}`);
  assert.deepEqual((await invoke("ticker")).lines.slice(1), lines.slice(1));
  // Title nhận lại đủ giá trị từ app vừa mở.
  await h.call("Function=SetText&Input=15&SelectedName=HomeName.Text&Value=x");
  await invoke("resend_titles");
  await until(() => field(15, "HomeName.Text"), "Sông Lam");
  // Trang trên điện thoại tự nối lại, không phải nhập PIN.
  await phone.locator('.tablet[data-link="live"]').waitFor({ timeout: 10000 });
});
