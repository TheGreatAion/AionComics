import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const tauriDir = path.join(root, "src-tauri");
const outDir = path.join(tauriDir, "gen", "thumb");

mkdirSync(outDir, { recursive: true });

if (process.platform !== "win32") {
  process.exit(0);
}

const debug = process.argv.includes("--debug") || process.env.TAURI_ENV_DEBUG === "true";
const triple = process.env.TAURI_ENV_TARGET_TRIPLE;

const args = ["build", "--manifest-path", path.join(tauriDir, "Cargo.toml"), "-p", "aion-thumb"];
if (!debug) args.push("--release");
if (triple) args.push("--target", triple);

execFileSync("cargo", args, { cwd: root, stdio: "inherit" });

const profile = debug ? "debug" : "release";
const built = triple
  ? path.join(tauriDir, "target", triple, profile, "aion_thumb.dll")
  : path.join(tauriDir, "target", profile, "aion_thumb.dll");

copyFileSync(built, path.join(outDir, "aion_thumb.dll"));
