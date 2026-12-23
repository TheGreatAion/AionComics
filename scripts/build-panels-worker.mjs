// Everything Advanced Guided View needs, gathered in src-tauri/gen/panels for the installer: the
// helper program, built here, and the model with its runtime. Those are too big for the repository:
// they are put in that folder once, or copied from the folder named in AION_PANELS_PACK. Without
// them the app builds and runs, with standard Guided View only.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** The SHA-256 of each: the runtime is a program AionComics runs, so only these exact files go in. */
const PACK = {
  "kilo89.onnx": "4220783d78a748bcfb60dee0b623c7f0a21b7c98d4a1511e5b503dc5faf6fac6",
  "onnxruntime.dll": "e7eedec6a6f26dc39dc948276a75ef6d2bee3fff944d874ceed0bbd3b97bff40",
  "DirectML.dll": "9c9e6d822561c6c41b90e6994b3e8857cf1d66dbfb1e0c4c799c7c89b4e92da1",
  "LICENSES.txt": "d0c2f99a0ac8e3cb1b3d08fc011c401b5e4776e218c6a2ccc1ae3e6340f01b52",
};

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const tauriDir = path.join(root, "src-tauri");
const outDir = path.join(tauriDir, "gen", "panels");

mkdirSync(outDir, { recursive: true });

if (process.platform !== "win32") {
  process.exit(0);
}

const missing = [];
for (const [name, sha] of Object.entries(PACK)) {
  const file = path.join(outDir, name);
  if (!existsSync(file) && process.env.AION_PANELS_PACK) copyFileSync(path.join(process.env.AION_PANELS_PACK, name), file);
  if (!existsSync(file)) missing.push(name);
  else if (createHash("sha256").update(readFileSync(file)).digest("hex") !== sha) {
    console.error(`${file} isn't the released file.`);
    process.exit(1);
  }
}
if (missing.length) {
  console.warn(`\nWARNING: building without Advanced Guided View. Missing from ${outDir}: ${missing.join(", ")}\n`);
  // A signed build is one that goes out to people.
  if (process.env.TAURI_SIGNING_PRIVATE_KEY || process.env.TAURI_SIGNING_PRIVATE_KEY_PATH) process.exit(1);
}

const debug = process.argv.includes("--debug") || process.env.TAURI_ENV_DEBUG === "true";
const triple = process.env.TAURI_ENV_TARGET_TRIPLE;

const args = ["build", "--manifest-path", path.join(tauriDir, "Cargo.toml"), "-p", "aion-panels"];
if (!debug) args.push("--release");
if (triple) args.push("--target", triple);

execFileSync("cargo", args, { cwd: root, stdio: "inherit" });

const profile = debug ? "debug" : "release";
const targetDir = process.env.CARGO_TARGET_DIR ? path.resolve(root, process.env.CARGO_TARGET_DIR) : path.join(tauriDir, "target");
copyFileSync(path.join(targetDir, triple ?? "", profile, "aion-panels.exe"), path.join(outDir, "aion-panels.exe"));
