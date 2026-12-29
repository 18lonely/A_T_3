// Gom giấy phép của mọi thư viện nằm trong EXE vào một file, để kèm bộ cài.
// Chỉ đọc những gì cargo và npm đã tải sẵn, không dùng mạng.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const root = join(import.meta.dirname, "..");
const LICENSE = /^(licen[sc]e|copying|notice|unlicense|copyright)/i;
/** Giấy phép cho phép dùng trong app đóng gói. Gặp loại khác thì dừng để người xem lại. */
const ALLOWED = new Set(["MIT", "MIT-0", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "0BSD", "ISC", "Zlib", "BSL-1.0", "Unlicense", "CC0-1.0", "Unicode-3.0", "MPL-2.0", "OFL-1.1"]);

const texts = (folder) =>
  readdirSync(folder, { withFileTypes: true })
    .filter((f) => f.isFile() && LICENSE.test(f.name))
    .map((f) => readFileSync(join(folder, f.name), "utf8").replaceAll("\r\n", "\n").trim());

/** Biểu thức như `(MIT OR GPL-2.0) AND BSD-3-Clause`: mỗi vế AND phải có ít nhất một loại được phép. */
export function allowed(expression) {
  const parts = expression.replaceAll("/", " OR ").replace(/[()]/g, "").split(/ AND /);
  return parts.every((part) => part.split(/ OR /).some((name) => ALLOWED.has(name.trim())));
}

function crates() {
  const meta = JSON.parse(
    execFileSync("cargo", ["metadata", "--offline", "--locked", "--format-version", "1", "--filter-platform", "x86_64-pc-windows-msvc"], { cwd: root, maxBuffer: 1 << 28 }),
  );
  const packages = new Map(meta.packages.map((p) => [p.id, p]));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const seen = new Set([meta.packages.find((p) => p.name === "recmedia-director").id]);
  // Thư viện chỉ dùng lúc biên dịch hay kiểm thử thì không nằm trong EXE.
  for (const id of seen)
    for (const dep of nodes.get(id).deps) if (dep.dep_kinds.some((k) => k.kind === null)) seen.add(dep.pkg);
  return [...seen]
    .map((id) => packages.get(id))
    .filter((p) => p.source)
    .map((p) => ({ name: p.name, version: p.version, license: p.license ?? "", from: p.repository ?? "", by: p.authors.join(", "), texts: texts(dirname(p.manifest_path)) }));
}

function modules() {
  const lock = JSON.parse(readFileSync(join(root, "package-lock.json"), "utf8")).packages;
  const found = Object.entries(lock).filter(([path, p]) => path && !p.dev && !p.optional && existsSync(join(root, path)));
  return found.map(([path, p]) => {
    const info = JSON.parse(readFileSync(join(root, path, "package.json"), "utf8"));
    const from = typeof info.repository === "string" ? info.repository : (info.repository?.url ?? "");
    const by = typeof info.author === "string" ? info.author : (info.author?.name ?? "");
    return { name: info.name, version: p.version, license: info.license ?? "", from, by, texts: texts(join(root, path)) };
  });
}

const all = [...crates(), ...modules()].sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
const strange = all.filter((p) => !allowed(p.license));
if (strange.length) {
  console.error("Giấy phép cần người xem lại:", strange.map((p) => `${p.name} (${p.license || "không ghi"})`).join(", "));
  process.exit(1);
}

// Nhiều thư viện dùng chung nguyên văn một bản, nên mỗi bản chỉ in một lần.
const bodies = new Map();
for (const p of all) for (const text of p.texts) bodies.set(text, [...(bodies.get(text) ?? []), `${p.name} ${p.version}`]);
const missing = all.filter((p) => !p.texts.length);
const line = "=".repeat(78);
const out = [
  "THƯ VIỆN BÊN THỨ BA TRONG RECMEDIA DIRECTOR",
  "",
  "Mỗi thư viện giữ giấy phép riêng ghi dưới đây. Mã nguồn của các thư viện MPL-2.0 tải được ở",
  "địa chỉ ghi cạnh tên, và app dùng nguyên bản, không sửa.",
  "",
  ...all.map((p) => `${p.name} ${p.version} · ${p.license}${p.from ? ` · ${p.from}` : ""}`),
  "",
  ...(missing.length
    ? [line, "Các thư viện sau không kèm nguyên văn giấy phép trong gói. Chúng dùng giấy phép chuẩn cùng tên, in ở", "phần dưới, với bản quyền thuộc về:", "", ...missing.map((p) => `${p.name} ${p.version} · ${p.license} · © ${p.by || "các tác giả"}`), ""]
    : []),
  ...[...bodies].flatMap(([text, users]) => [line, `Dùng cho: ${users.join(", ")}`, line, "", text, ""]),
];
const file = join(root, "apps/desktop/licenses/thu-vien.txt");
writeFileSync(file, out.join("\n"));
console.log(`${all.length} thư viện, ${bodies.size} bản giấy phép, ${missing.length} thư viện không kèm nguyên văn → ${file}`);
