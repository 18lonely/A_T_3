// Dựng icon app từ ui/public/logo.svg: node scripts/icons.mjs. Vẽ bằng Edge có sẵn trong Windows.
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
} finally {
  await browser.close();
}
