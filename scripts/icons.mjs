// Dựng icon app từ ui/public/logo.svg và hình của bộ cài: node scripts/icons.mjs. Vẽ bằng Edge có sẵn trong Windows.
// Dấu máy quay nằm trên ô trắng, để rõ trên thanh tác vụ sáng lẫn tối và không lẫn với RecMedia Prompter.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chromium } from "playwright-core";

const root = join(import.meta.dirname, "..");
const out = join(root, "apps/desktop/icons");
const mark = readFileSync(join(root, "ui/public/logo.svg"), "utf8").match(/ d="([^"]+)"/)[1];
// Từ 32 px trở xuống đường cắt trong tam giác chỉ còn là vết mờ, nên bỏ đi: nối hai mảnh thành một tam giác.
const small = mark.replace(/M76 131\.7.*$/, "M76 152.5V68Q76 59 84.5 59Q87.5 59 90.3 60.5L161.5 101Q167.5 104.8 167.5 110.2Q167.5 115.5 161.5 119.3L89.5 160.2Q87 161.5 84.5 161.5Q76 161.5 76 152.5Z");

const icon = (size) => {
  const tiny = size <= 32;
  const scale = tiny ? 0.94 : 0.8;
  // Khung của dấu là 14–242 ngang, 41–215 dọc: đưa tâm khung về tâm ô.
  const place = `translate(128 128) scale(${scale}) translate(-128 -127.8)`;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 256 256">
    <rect x="4" y="4" width="248" height="248" rx="${tiny ? 40 : 52}" fill="#fff" stroke="#d8dade" stroke-width="${tiny ? 0 : 4}"/>
    <path fill="#c01e2e" fill-rule="evenodd" transform="${place}" d="${tiny ? small : mark}"/></svg>`;
};

// Trang của bộ cài nền trắng, nên hình cũng nền trắng và dùng logo chữ đen.
const wordmark = `data:image/png;base64,${readFileSync(join(root, "ui/src/shared/brand/brand-light.png")).toString("base64")}`;
const installer = {
  "installer-header.bmp": [150, 57, `<img src="${wordmark}" style="position:absolute;left:12px;top:17px;width:126px">`],
  "installer-side.bmp": [
    164,
    314,
    `<img src="${wordmark}" style="position:absolute;left:18px;top:32px;width:128px">
     <svg viewBox="70 52 104 116" style="position:absolute;left:-36px;bottom:-28px;width:220px" fill="#ecedee"><path d="${mark.slice(mark.indexOf("M76 131.7"))}"/></svg>
     <i style="position:absolute;inset:0 0 0 auto;width:1px;background:#d3d5da"></i>`,
  ],
};
/** BMP 24 bit, hàng dưới cùng đứng trước: định dạng duy nhất NSIS nhận chắc chắn. */
function bitmap(width, height, rgba) {
  const line = Math.ceil((width * 3) / 4) * 4;
  const file = Buffer.alloc(54 + line * height);
  file.write("BM");
  file.writeUInt32LE(file.length, 2);
  file.writeUInt32LE(54, 10);
  file.writeUInt32LE(40, 14);
  file.writeInt32LE(width, 18);
  file.writeInt32LE(height, 22);
  file.writeUInt16LE(1, 26);
  file.writeUInt16LE(24, 28);
  file.writeUInt32LE(line * height, 34);
  for (let y = 0; y < height; y++)
    for (let x = 0; x < width; x++) {
      const from = ((height - 1 - y) * width + x) * 4;
      const to = 54 + y * line + x * 3;
      file[to] = rgba[from + 2];
      file[to + 1] = rgba[from + 1];
      file[to + 2] = rgba[from];
    }
  return file;
}

const browser = await chromium.launch({ channel: "msedge" });
try {
  const page = await browser.newPage();
  const draw = async (size) => {
    await page.setViewportSize({ width: size, height: size });
    await page.setContent(`<body style="margin:0;font-size:0">${icon(size)}`);
    return page.screenshot({ omitBackground: true });
  };
  // Ảnh 32 px đứng đầu: Tauri lấy ảnh đầu tiên cho cửa sổ và khay hệ thống.
  const sizes = [32, 16, 20, 24, 40, 48, 64, 256];
  const images = [];
  for (const size of sizes) images.push(await draw(size));
  const head = Buffer.alloc(6 + 16 * sizes.length);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(sizes.length, 4);
  let offset = head.length;
  sizes.forEach((size, i) => {
    const at = 6 + 16 * i;
    head[at] = head[at + 1] = size % 256;
    head.writeUInt16LE(1, at + 4);
    head.writeUInt16LE(32, at + 6);
    head.writeUInt32LE(images[i].length, at + 8);
    head.writeUInt32LE(offset, at + 12);
    offset += images[i].length;
  });
  writeFileSync(join(out, "icon.ico"), Buffer.concat([head, ...images]));
  writeFileSync(join(out, "32x32.png"), images[0]);
  writeFileSync(join(out, "128x128.png"), await draw(128));
  for (const [name, [width, height, content]] of Object.entries(installer)) {
    await page.setViewportSize({ width, height });
    await page.setContent(`<body style="margin:0;height:100vh;position:relative;overflow:hidden;background:#fff">${content}`);
    await page.evaluate(() => Promise.all([...document.images].map((image) => image.decode())));
    const picture = (await page.screenshot()).toString("base64");
    const pixels = await page.evaluate(async (picture) => {
      const image = new Image();
      image.src = `data:image/png;base64,${picture}`;
      await image.decode();
      const canvas = new OffscreenCanvas(image.width, image.height).getContext("2d");
      canvas.drawImage(image, 0, 0);
      return [...canvas.getImageData(0, 0, image.width, image.height).data];
    }, picture);
    writeFileSync(join(out, name), bitmap(width, height, pixels));
  }
} finally {
  await browser.close();
}
