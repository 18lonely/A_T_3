// Dựng tài liệu người dùng thành một file HTML duy nhất, mở được khi không có mạng.
// Nguồn: docs/huong-dan.html và docs/img. Quy ước trong nguồn:
//   <b>…</b>   tên đúng như trên app, được đối chiếu với vi.ftl
//   <em>…</em> tên ở phần mềm khác như Windows, vMix, Companion
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const read = (path, kind) => readFileSync(join(root, path), kind);
const { version } = JSON.parse(read("package.json", "utf8"));
let body = read("docs/huong-dan.html", "utf8");
const wrong = [];

const labels = new Set(["GO", "OVL", "CAT", "Companion"]);
for (const line of read("ui/src/shared/vi.ftl", "utf8").split("\n")) {
  const value = /^(?:[\w-]+|\s+\*?\[\w+\])\s*=?\s*(.+)$/.exec(line)?.[1];
  if (value) labels.add(value.trim());
}
for (const [, text] of body.matchAll(/<b>(.*?)<\/b>/g)) if (!labels.has(text)) wrong.push(`không có trên app: “${text}”`);

const ids = new Set([...body.matchAll(/ id="([^"]+)"/g)].map((m) => m[1]));
for (const [, id] of body.matchAll(/href="#([^"]+)"/g)) if (!ids.has(id)) wrong.push(`liên kết hỏng: #${id}`);
for (const [, text] of body.matchAll(/(\d+\.\d+\.\d+[\w.-]*?)_x64-setup/g)) if (text !== version) wrong.push(`tên bộ cài ghi ${text}, app là ${version}`);

const used = new Set();
body = body.replace(/src="img\/([^"]+)"/g, (_, name) => {
  used.add(name);
  const data = read(`docs/img/${name}`);
  // Kích thước nằm ở đầu file PNG. Ghi sẵn để trang không nhảy khi mở.
  return `src="data:image/png;base64,${data.toString("base64")}" width="${data.readUInt32BE(16)}" height="${data.readUInt32BE(20)}"`;
});
for (const name of readdirSync(join(root, "docs/img"))) if (!used.has(name)) wrong.push(`ảnh thừa: ${name}`);
if (wrong.length) {
  console.error(wrong.join("\n"));
  process.exit(1);
}

const ranges = {
  vietnamese: "U+0102-0103,U+0110-0111,U+0128-0129,U+0168-0169,U+01A0-01A1,U+01AF-01B0,U+0300-0301,U+0303-0304,U+0308-0309,U+0323,U+0329,U+1EA0-1EF9,U+20AB",
  latin: "U+0000-00FF,U+0131,U+0152-0153,U+02BB-02BC,U+02C6,U+02DA,U+02DC,U+2000-206F,U+20AC,U+2122,U+2190-2193,U+2212",
};
const fonts = Object.entries(ranges).map(([name, range]) => {
  const data = read(`node_modules/@fontsource-variable/roboto/files/roboto-${name}-wght-normal.woff2`).toString("base64");
  return `@font-face{font-family:Roboto;font-weight:100 900;src:url(data:font/woff2;base64,${data}) format("woff2");unicode-range:${range}}`;
});
const contents = [...body.matchAll(/<section id="([^"]+)">\s*<h2>(.*?)<\/h2>/g)].map(([, id, title]) => `<li><a href="#${id}">${title}</a></li>`);

const css = `
*{box-sizing:border-box}
html{scroll-behavior:smooth;scroll-padding-top:1rem}
body{margin:0;font:16px/1.6 Roboto,sans-serif;color:#17181b;background:#fff}
.page{display:grid;grid-template-columns:260px minmax(0,780px);gap:56px;max-width:1160px;margin:0 auto;padding:32px 24px 96px}
nav{position:sticky;top:0;align-self:start;max-height:100vh;overflow:auto;padding:16px 0;font-size:15px}
nav ol{list-style:none;margin:0;padding:0}
nav a{display:block;padding:4px 0;color:#4a4c54;text-decoration:none}
nav a:hover{color:#17181b;text-decoration:underline}
header img{display:block;width:200px;height:auto}
header h1{font-size:34px;line-height:1.2;margin:24px 0 4px}
header p{margin:0;color:#5f626b}
h2{font-size:25px;line-height:1.3;margin:56px 0 12px;padding-top:20px;border-top:1px solid #d3d5da}
h3{font-size:18px;margin:28px 0 8px}
p,ul,ol,dl,table{margin:0 0 14px}
li{margin:5px 0}
a{color:inherit;text-decoration-color:#7c7f88;text-underline-offset:3px}
a:hover{text-decoration-color:currentcolor}
em{font-style:normal;color:#4a4c54;background:#ecedee;border-radius:4px;padding:1px 5px}
code{font:14px/1.4 Consolas,monospace;background:#ecedee;border-radius:4px;padding:1px 5px;overflow-wrap:anywhere}
kbd{font:500 13px/1.4 Roboto,sans-serif;border:1px solid #7c7f88;border-bottom-width:2px;border-radius:5px;padding:1px 6px;white-space:nowrap}
b{font-weight:600}
.red{color:#b91c1c;font-weight:600}.green{color:#166534;font-weight:600}
figure{margin:18px 0 22px}
figure img{display:block;max-width:100%;height:auto;border-radius:8px;border:1px solid #d3d5da}
figure.half img{max-width:min(100%,460px)}
figcaption{font-size:14px;color:#5f626b;margin-top:6px}
.note{background:#f1f1f3;border-radius:8px;padding:12px 16px;margin:16px 0}
.note.warn{background:#fff4e0}
.note>:last-child{margin-bottom:0}
table{border-collapse:collapse;width:100%;font-size:15px}
th,td{text-align:left;vertical-align:top;padding:8px 12px 8px 0;border-bottom:1px solid #d3d5da}
th{font-weight:600;color:#5f626b}
td:first-child{min-width:150px}
dt{font-weight:600;margin-top:10px}dd{margin:2px 0 0}
.check{list-style:none;padding:0}
.check li{padding-left:30px;position:relative;margin:9px 0}
.check li::before{content:"";position:absolute;left:0;top:4px;width:16px;height:16px;border:1.75px solid #5f626b;border-radius:4px}
@media(max-width:900px){.page{grid-template-columns:minmax(0,1fr);gap:8px;padding:16px 16px 64px}nav{position:static;max-height:none}}
@media print{.page{display:block;max-width:none;padding:0}nav a{color:inherit}h2{break-after:avoid}h3{break-after:avoid}figure,tr,.note{break-inside:avoid}figure img{max-height:15cm;width:auto}}
@page{margin:18mm 16mm}
`;
const logo = read("ui/src/shared/brand/brand-light.png").toString("base64");
const html = `<!doctype html>
<html lang="vi">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Hướng dẫn sử dụng RecMedia Director</title>
<style>${fonts.join("")}${css}</style>
</head>
<body>
<div class="page">
<nav aria-label="Mục lục"><ol>${contents.join("")}</ol></nav>
<main>
<header><img alt="RecMedia" width="471" height="88" src="data:image/png;base64,${logo}"><h1>Hướng dẫn sử dụng RecMedia Director</h1><p>Phiên bản ${version}</p></header>
${body}
</main>
</div>
</body>
</html>
`;
writeFileSync(join(root, "docs/huong-dan-su-dung.html"), html);
console.log(`docs/huong-dan-su-dung.html, ${(html.length / 1e6).toFixed(1)} MB, ${contents.length} mục, ${used.size} ảnh`);
