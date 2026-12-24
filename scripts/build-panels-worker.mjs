// Gathers what the installer puts beside AionComics.exe for Advanced Guided View. The model, and the
// part that opens it (gen/panels/lock), aren't in the repository: without them it is left out.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

/** The SHA-256 of each: the runtime is a program AionComics runs, so only these exact files go in. */
const PACK = {
  "kilo89.onnx": "4220783d78a748bcfb60dee0b623c7f0a21b7c98d4a1511e5b503dc5faf6fac6",
  "onnxruntime.dll": "e7eedec6a6f26dc39dc948276a75ef6d2bee3fff944d874ceed0bbd3b97bff40",
  "DirectML.dll": "9c9e6d822561c6c41b90e6994b3e8857cf1d66dbfb1e0c4c799c7c89b4e92da1",
  "LICENSES.txt": "d0c2f99a0ac8e3cb1b3d08fc011c401b5e4776e218c6a2ccc1ae3e6340f01b52",
};

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const tauriDir = path.join(root, "src-tauri");
const inputs = path.join(tauriDir, "gen", "panels");
const outDir = path.join(inputs, "bundle");

mkdirSync(outDir, { recursive: true });

if (process.platform !== "win32") {
  process.exit(0);
}

const missing = [];
const files = new Map();
for (const [name, sha] of Object.entries(PACK)) {
  const file = path.join(process.env.AION_PANELS_PACK || inputs, name);
  if (!existsSync(file)) {
    missing.push(name);
    continue;
  }
  const bytes = readFileSync(file);
  if (createHash("sha256").update(bytes).digest("hex") !== sha) throw new Error(`Unexpected file: ${file}`);
  files.set(name, bytes);
}
const lockFile = path.join(inputs, "lock", "seal.mjs");
if (!existsSync(lockFile)) missing.push("lock");
if (missing.length) {
  if (existsSync(path.join(outDir, "kilo89.pack"))) throw new Error("Missing inputs for an existing panel bundle.");
  console.warn(`\nWARNING: building without Advanced Guided View. Missing inputs: ${missing.join(", ")}\n`);
  // A signed build is one that goes out to people.
  if (process.env.TAURI_SIGNING_PRIVATE_KEY || process.env.TAURI_SIGNING_PRIVATE_KEY_PATH) process.exit(1);
  process.exit(0);
}

const lock = await import(pathToFileURL(lockFile).href);
lock.prepare();

const debug = process.argv.includes("--debug") || process.env.TAURI_ENV_DEBUG === "true";
const triple = process.env.TAURI_ENV_TARGET_TRIPLE;

const args = ["build", "--manifest-path", path.join(tauriDir, "Cargo.toml"), "-p", "aion-panels"];
if (!debug) args.push("--release");
if (triple) args.push("--target", triple);

execFileSync("cargo", args, { cwd: root, stdio: "inherit" });

const profile = debug ? "debug" : "release";
const targetDir = process.env.CARGO_TARGET_DIR ? path.resolve(root, process.env.CARGO_TARGET_DIR) : path.join(tauriDir, "target");
files.set("aion-panels.exe", readFileSync(path.join(targetDir, triple ?? "", profile, "aion-panels.exe")));

files.set("KILO89-LICENSE.txt", readFileSync(path.join(root, "KILO89-LICENSE.txt")));
files.set("kilo89.pack", lock.seal(files));
files.delete("kilo89.onnx");
for (const [name, bytes] of files) {
  const file = path.join(outDir, name);
  // Left alone when it is the same, so nothing is built again for it.
  if (!existsSync(file) || !readFileSync(file).equals(bytes)) writeFileSync(file, bytes);
}
