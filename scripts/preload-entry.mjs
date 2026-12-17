// Injects modulepreload/stylesheet/font preload links for the SPA's sole entry route (`nodes/2`)
// into `build/index.html` so WebView2 fetches the page bundle, CSS, and primary Latin fonts at
// t=0 instead of waiting for SvelteKit's client router to discover them after JS boots.

import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const buildDir = path.join(root, "build");
const indexPath = path.join(buildDir, "index.html");
const entryDir = path.join(buildDir, "_app", "immutable", "entry");
const assetsDir = path.join(buildDir, "_app", "immutable", "assets");

const appFile = readdirSync(entryDir).find((f) => f.startsWith("app.") && f.endsWith(".js"));
if (!appFile) process.exit(0);

const appSrc = readFileSync(path.join(entryDir, appFile), "utf8");
const depsMatch = appSrc.match(/m\.f=\[([^\]]*)\]/);
const node2Match = appSrc.match(/import\([`"']\.\.\/nodes\/2\.[^`"']+[`"']\),__vite__mapDeps\(\[([0-9,]+)\]\)/);
if (!depsMatch || !node2Match) process.exit(0);

const allDeps = JSON.parse(`[${depsMatch[1]}]`);
const node2Indices = node2Match[1].split(",").map(Number);

let html = readFileSync(indexPath, "utf8");
const extra = [];

for (const idx of node2Indices) {
  const rel = allDeps[idx];
  if (typeof rel !== "string" || !rel.startsWith("../")) continue;
  const href = `/_app/immutable/${rel.slice(3)}`;
  if (html.includes(href)) continue;
  if (href.endsWith(".js")) {
    extra.push(`\t\t<link href="${href}" rel="modulepreload">`);
  } else if (href.endsWith(".css")) {
    extra.push(`\t\t<link href="${href}" rel="stylesheet">`);
  }
}

// Preload the primary Latin UI and display font subsets painted on Home.
for (const prefix of ["geist-latin-wght-normal.", "bebas-neue-latin-400-normal."]) {
  const font = readdirSync(assetsDir).find((f) => f.startsWith(prefix) && f.endsWith(".woff2"));
  if (!font) continue;
  const href = `/_app/immutable/assets/${font}`;
  if (!html.includes(href)) {
    extra.push(`\t\t<link href="${href}" rel="preload" as="font" type="font/woff2" crossorigin>`);
  }
}

if (extra.length) {
  html = html.replace("</head>", `${extra.join("\n")}\n  </head>`);
  writeFileSync(indexPath, html);
}
