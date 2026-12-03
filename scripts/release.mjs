// Prepare a release on this machine. Never pushes anything.
//
//   npm run release 0.2.0
//
// 1. Checks the working tree is clean, the version is newer (or, for the very first
//    release, the current one) and the tag is free.
// 2. Sets the version everywhere (scripts/version.mjs).
// 3. Turns CHANGELOG.md's [Unreleased] section into [0.2.0] - <today>, with a new empty
//    [Unreleased] above it.
// 4. Commits "chore: release v0.2.0" and creates the tag v0.2.0.
//
// Then push with `git push origin main v0.2.0` when you are ready: that starts the
// release workflow, which builds a draft GitHub release.
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, encoding: "utf8" }).trim();
const fail = (message) => {
  console.error(message);
  process.exit(1);
};

const version = process.argv[2]?.replace(/^v/, "");
if (!version || !/^\d+\.\d+\.\d+$/.test(version)) fail("Usage: npm run release <x.y.z>");
const tag = `v${version}`;

// 1. Preconditions.
if (run("git", ["status", "--porcelain"])) fail("Commit or stash your changes first: the release commit holds only the version bump.");
let tagExists = true;
try {
  run("git", ["rev-parse", "-q", "--verify", `refs/tags/${tag}`]);
} catch {
  tagExists = false;
}
if (tagExists) fail(`The tag ${tag} already exists.`);
const current = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).version;
const parts = (v) => v.split(/[.-]/).slice(0, 3).map(Number);
const newer = (a, b) => {
  const [x, y] = [parts(a), parts(b)];
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
  return false;
};
// The first release may ship the version the project already has; after that, each one
// must be newer.
const firstRelease = !run("git", ["tag", "--list", "v*"]);
const sameAsCurrent = !newer(version, current) && !newer(current, version);
if (!newer(version, current) && !(firstRelease && sameAsCurrent))
  fail(`${version} is not newer than the current version, ${current}.`);

// The changelog needs notes for this release: checked before anything changes.
const changelogPath = join(root, "CHANGELOG.md");
const changelog = readFileSync(changelogPath, "utf8");
const eol = changelog.includes("\r\n") ? "\r\n" : "\n";
const lines = changelog.split(/\r?\n/);
const start = lines.findIndex((l) => /^## \[Unreleased\]/i.test(l));
if (start === -1) fail("CHANGELOG.md has no ## [Unreleased] section.");
const next = lines.findIndex((l, i) => i > start && /^## \[/.test(l));
const notes = lines.slice(start + 1, next === -1 ? undefined : next).join("\n").trim();
if (!notes) fail("The [Unreleased] section of CHANGELOG.md is empty. Add the release notes first.");

// 2. Version everywhere.
run(process.execPath, [join(root, "scripts", "version.mjs"), "set", version]);

// 3. Changelog.
const today = new Date().toISOString().slice(0, 10);
lines.splice(start, 1, "## [Unreleased]", "", `## [${version}] - ${today}`);
writeFileSync(changelogPath, lines.join(eol));

// 4. Commit and tag.
const files = ["package.json", "package-lock.json", "src-tauri/Cargo.toml", "src-tauri/Cargo.lock", "CHANGELOG.md"];
run("git", ["add", ...files]);
run("git", ["commit", "-m", `chore: release ${tag}`]);
run("git", ["tag", "-a", tag, "-m", `Wipe ${tag}`]);

console.log(`Committed and tagged ${tag}. Nothing was pushed.`);
console.log(`When you are ready, push to start the release build:\n\n  git push origin main ${tag}\n`);
