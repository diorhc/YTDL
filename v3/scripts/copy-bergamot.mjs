// Copies the Bergamot translation worker (WebAssembly, MPL-2.0) from
// node_modules into public/bergamot, where the app loads it as a Web Worker.
// Runs before `dev` and `build`.
import { copyFileSync, existsSync, mkdirSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const from = join(root, "node_modules", "@browsermt", "bergamot-translator", "worker");
const to = join(root, "public", "bergamot");
const files = [
  "translator-worker.js",
  "bergamot-translator-worker.js",
  "bergamot-translator-worker.wasm",
];

if (!existsSync(from)) {
  console.warn("[copy-bergamot] @browsermt/bergamot-translator is not installed; offline translation disabled");
  process.exit(0);
}
mkdirSync(to, { recursive: true });
for (const f of files) {
  const src = join(from, f);
  const dst = join(to, f);
  if (existsSync(dst) && statSync(dst).size === statSync(src).size) continue;
  copyFileSync(src, dst);
}
