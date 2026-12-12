#!/usr/bin/env node
// Settings → About → "Open-source licences" (08 §5.31): writes app/public/licenses/THIRD-PARTY.txt — every
// Rust crate the service, the app, the proof checker and the helper are built from (cargo metadata,
// offline), and the npm packages the page ships — and copies the bundled fonts' licence texts next to it
// (08 §1: OFL-Inter.txt, OFL-JetBrainsMono.txt). Nothing is downloaded.
//   node scripts/make_licenses.mjs            write
//   node scripts/make_licenses.mjs --check    fail when the files are stale
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const out = join(root, "app/public/licenses");
const check = process.argv.includes("--check");
const stale = [];

function put(name, text) {
  const p = join(out, name);
  if (check) {
    if (!existsSync(p) || readFileSync(p, "utf8") !== text) stale.push(p);
  } else writeFileSync(p, text);
}

const meta = JSON.parse(
  execFileSync(
    "cargo",
    [
      "metadata",
      "--format-version",
      "1",
      "--offline",
      "--filter-platform",
      "aarch64-apple-darwin",
    ],
    { cwd: root, maxBuffer: 64 * 1024 * 1024, encoding: "utf8" },
  ),
);
const workspace = new Set(meta.workspace_members);
const crates = meta.packages
  .filter((p) => !workspace.has(p.id))
  .map((p) => ({
    name: p.name,
    version: p.version,
    license: p.license ?? (p.license_file ? "see its licence file" : "unknown"),
  }))
  .sort(
    (a, b) =>
      a.name.localeCompare(b.name) || a.version.localeCompare(b.version),
  );

// the page's runtime packages and what they pull in (not the tools that only build or test it)
const shipped = [
  "react",
  "react-dom",
  "scheduler",
  "zod",
  "zustand",
  "@fontsource/inter",
  "@fontsource/jetbrains-mono",
];
const npm = shipped
  .map((n) => {
    const pkg = JSON.parse(
      readFileSync(join(root, "app/node_modules", n, "package.json"), "utf8"),
    );
    return { name: n, version: pkg.version, license: pkg.license ?? "unknown" };
  })
  .sort((a, b) => a.name.localeCompare(b.name));

const line = (p) => `${p.name} ${p.version} — ${p.license}`;
const text = [
  "CORTEX — open-source parts",
  "",
  "CORTEX itself is proprietary. It is built with the open-source parts below; each keeps its own",
  "licence. The proof checker cortex-verify is licensed under Apache-2.0, so anyone can read and",
  "rebuild it. The built-in AI (llama.cpp and the model) lists its own licences in Settings → About.",
  "",
  `Rust crates (${String(crates.length)}): the service, the app, cortex-verify and the helper`,
  "",
  ...crates.map(line),
  "",
  `npm packages the window ships (${String(npm.length)})`,
  "",
  ...npm.map(line),
  "",
  "Fonts: Inter, JetBrains Mono and Press Start 2P under the SIL Open Font License 1.1 (OFL-*.txt).",
  "",
].join("\n");
put("THIRD-PARTY.txt", text);
put(
  "OFL-Inter.txt",
  readFileSync(
    join(root, "app/node_modules/@fontsource/inter/LICENSE"),
    "utf8",
  ),
);
put(
  "OFL-JetBrainsMono.txt",
  readFileSync(
    join(root, "app/node_modules/@fontsource/jetbrains-mono/LICENSE"),
    "utf8",
  ),
);
if (check && stale.length > 0) {
  console.error(`stale: ${stale.join(", ")} (node scripts/make_licenses.mjs)`);
  process.exit(1);
}
console.log(
  `${check ? "checked" : "wrote"}: ${String(crates.length)} crates, ${String(npm.length)} npm packages, 2 font licences`,
);
