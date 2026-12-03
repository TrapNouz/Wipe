// Keep Wipe's version the same everywhere.
//
//   node scripts/version.mjs set 0.2.0     write it to package.json, package-lock.json,
//                                          src-tauri/Cargo.toml and Cargo.lock
//                                          (tauri.conf.json reads package.json)
//   node scripts/version.mjs check v0.2.0  fail unless every file has this version
//                                          (the release workflow runs this on the tag)
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const file = (p) => join(root, p);
const SEMVER = /^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/;

const [command, raw] = process.argv.slice(2);
const version = raw?.replace(/^v/, "");
if (!["set", "check"].includes(command) || !version || !SEMVER.test(version)) {
  console.error("Usage: node scripts/version.mjs set|check <x.y.z>");
  process.exit(2);
}

/** The `version = "..."` line of Cargo.toml's [package] table. */
const CARGO_VERSION = /(\[package\][^[]*?\nversion\s*=\s*")([^"]+)(")/;
/** Wipe's own entry in Cargo.lock (CI builds with --locked, so it must match). */
const LOCK_VERSION = /(\[\[package\]\]\r?\nname = "wipe"\r?\nversion = ")([^"]+)(")/;

function current() {
  const pkg = JSON.parse(readFileSync(file("package.json"), "utf8"));
  const lock = JSON.parse(readFileSync(file("package-lock.json"), "utf8"));
  const cargo = readFileSync(file("src-tauri/Cargo.toml"), "utf8").match(CARGO_VERSION)?.[2];
  const conf = JSON.parse(readFileSync(file("src-tauri/tauri.conf.json"), "utf8"));
  return {
    "package.json": pkg.version,
    "package-lock.json": lock.version,
    "src-tauri/Cargo.toml": cargo,
    "src-tauri/Cargo.lock": readFileSync(file("src-tauri/Cargo.lock"), "utf8").match(LOCK_VERSION)?.[2],
    "src-tauri/tauri.conf.json": conf.version === "../package.json" ? pkg.version : conf.version,
  };
}

if (command === "set") {
  const json = (p, edit) => {
    const data = JSON.parse(readFileSync(file(p), "utf8"));
    edit(data);
    writeFileSync(file(p), JSON.stringify(data, null, 2) + "\n");
  };
  json("package.json", (d) => (d.version = version));
  json("package-lock.json", (d) => {
    d.version = version;
    if (d.packages?.[""]) d.packages[""].version = version;
  });
  const cargo = readFileSync(file("src-tauri/Cargo.toml"), "utf8");
  if (!CARGO_VERSION.test(cargo)) throw new Error("No version in src-tauri/Cargo.toml [package]");
  writeFileSync(file("src-tauri/Cargo.toml"), cargo.replace(CARGO_VERSION, `$1${version}$3`));
  const lock = readFileSync(file("src-tauri/Cargo.lock"), "utf8");
  if (!LOCK_VERSION.test(lock)) throw new Error('No "wipe" package in src-tauri/Cargo.lock');
  writeFileSync(file("src-tauri/Cargo.lock"), lock.replace(LOCK_VERSION, `$1${version}$3`));
  console.log(`Version set to ${version}.`);
}

const found = current();
const wrong = Object.entries(found).filter(([, v]) => v !== version);
if (wrong.length) {
  for (const [p, v] of wrong) console.error(`${p} has ${v ?? "no version"}, expected ${version}`);
  process.exit(1);
}
console.log(`All files are at ${version}.`);
