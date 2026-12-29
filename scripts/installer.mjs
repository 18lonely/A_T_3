// Dựng bộ cài: npm run build:installer. Ra ở target/release/bundle/nsis.
// Bản này chưa ký số. Muốn ký thì thêm `bundle.windows.signCommand` trong tauri.conf.json.
import { spawnSync } from "node:child_process";
import { homedir } from "node:os";
import { join } from "node:path";

const root = join(import.meta.dirname, "..");
const run = (args, env = {}) => {
  const { status } = spawnSync(process.execPath, args, { cwd: root, stdio: "inherit", env: { ...process.env, ...env } });
  if (status !== 0) process.exit(status ?? 1);
};

run(["scripts/licenses.mjs"]);
run(["scripts/manual.mjs"]);

// EXE giữ đường dẫn mã nguồn trong thông báo lỗi. Đổi đi để không lộ tên người dùng của máy dựng.
const flags = [
  `--remap-path-prefix=${process.env.CARGO_HOME ?? join(homedir(), ".cargo")}=cargo`,
  `--remap-path-prefix=${root}=recmedia-director`,
  "-Clink-arg=/PDBALTPATH:%_PDB%",
];
run(["node_modules/@tauri-apps/cli/tauri.js", "build", "--ci", ...process.argv.slice(2)], { CARGO_ENCODED_RUSTFLAGS: flags.join("\x1f") });
