// Print the CHANGELOG.md section for one version, for the GitHub release body (and so
// for the notes the in-app updater shows).
//
//   node scripts/release-notes.mjs 0.2.0
//
// Fails when CHANGELOG.md has no `## [0.2.0]` section, so a release is never published
// without notes.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const version = process.argv[2]?.replace(/^v/, "");
if (!version) {
  console.error("Usage: node scripts/release-notes.mjs <x.y.z>");
  process.exit(2);
}

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const lines = readFileSync(join(root, "CHANGELOG.md"), "utf8").split(/\r?\n/);
const heading = (l) => /^## \[/.test(l);
const start = lines.findIndex((l) => l.startsWith(`## [${version}]`));
if (start === -1) {
  console.error(`CHANGELOG.md has no "## [${version}]" section. Rename [Unreleased] first.`);
  process.exit(1);
}
let end = lines.findIndex((l, i) => i > start && heading(l));
if (end === -1) end = lines.length;
// Drop link references like "[0.2.0]: https://..." at the bottom of the file.
const body = lines
  .slice(start + 1, end)
  .filter((l) => !/^\[[^\]]+\]:\s/.test(l))
  .join("\n")
  .trim();
if (!body) {
  console.error(`The ${version} section of CHANGELOG.md is empty.`);
  process.exit(1);
}
console.log(body);
