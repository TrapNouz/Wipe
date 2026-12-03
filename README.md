# Wipe

Uninstall Windows apps and remove every trace they leave behind.

Wipe lists every installed app (desktop, Microsoft Store and portable), runs the app's own
uninstaller, then scans the registry and the disk for leftovers. You review everything it
found, grouped and labelled by confidence, and Wipe removes only what you check. Every
uninstall is backed up and can be undone from the History screen.

> **Status:** early development. All six build stages (scaffold, CI, app detection, the
> apps list, uninstalling, History, the leftover scanner, auto-update, the release
> pipeline and animation polish) are done. No release has been published yet. See
> [CHANGELOG.md](CHANGELOG.md).

## Features

- **Finds everything:** registry uninstall entries (64-bit, 32-bit and per-user), Store
  apps, and portable apps in Program Files and `%LOCALAPPDATA%`.
- **Cleans thoroughly:** after the app's own uninstaller, Wipe looks for what it left in
  Program Files, ProgramData, AppData, the registry (`HKCU` and `HKLM\SOFTWARE`) and Start
  Menu and Desktop shortcuts. It also follows every place Windows records a path into
  the app's folders: startup entries, App Paths, SharedDLLs, MuiCache, compatibility
  settings, COM classes, ProgIDs and type libraries, file types and "Open with" lists,
  Windows Installer records, services, scheduled tasks, firewall rules and event log
  sources. A **Deep scan** (in Settings, or "Scan deeper" on the review screen) also
  searches every value under `SOFTWARE`, keys and folders one level down, and orphaned
  Windows Installer file records; what only it finds is Likely or Risky.
- **Cleans up later too:** History can scan any app uninstalled earlier, or all of them at
  once ("Scan all for leftovers"). "Find by name" looks for the leftovers of an app that
  is already gone and isn't listed anywhere, such as one removed outside Wipe.
- **Removes portable apps:** an app with no uninstaller is removed by moving its folder
  into the backup, so Undo puts it back.
- **Gets past locked keys:** when Wipe runs as administrator and a registry key refuses
  even that, Wipe backs it up, takes ownership of it and removes it. Only keys the
  safety rules allow are unlocked.
- **Safe by design:**
  - Leftovers are matched by install folder, exact app name or publisher-and-app name.
    Partial matches on short, common or shared names are never made.
  - Each item is labelled **Safe**, **Likely** or **Risky**. Safe and Likely items are
    checked by default. Risky items (similar names, a vendor's whole folder, anything in
    your own folders) start unchecked and need an extra confirmation.
  - Files in use by a running program are skipped, never half deleted.
  - `C:\Windows`, `HKLM\SYSTEM` and Microsoft/Windows component keys are never touched,
    and neither is anything another installed app still uses. In shared keys (Run,
    CLSID, Installer records...) only the one entry that belongs to the app is removed.
    Drivers, Windows services and tasks under `\Microsoft\` are never removed.
  - A System Restore point (can be turned off in Settings) and a compressed backup are
    made before anything is removed. Every deletion is logged.
  - Backups are small: one zstd-compressed archive per item, often under half the size
    of a zip. After each uninstall Wipe asks whether to keep the backup in History (for
    Undo) or delete it; Settings can make it always keep or never back up (faster, no
    Undo, History still lists what was removed). History entries can be deleted one by
    one or all at once.
  - Dry-run mode shows what would be removed without removing it.
- **Feels native:** a design in the spirit of macOS, with Mica, and light and dark mode
  that follow Windows. Everything moves with spring physics: the Uninstall button turns
  into a progress ring and then a checkmark, the scan shows a radar with live counters,
  sheets grow out of the button that opened them, and numbers count up. Turning off
  Windows' "Animation effects" stills the motion.
- **Updates itself** from GitHub Releases, with signed updates only.

## Where Wipe keeps its data

Everything lives in `%APPDATA%\Wipe`:

| Path | What it holds |
| --- | --- |
| `backups\<app>-<timestamp>\` | One folder per uninstall: `manifest.json` (shown in History), `registry\*.reg.zst` and `files\*.tar.zst` backups of everything Wipe removed (0.1.0 made `.reg` and `.zip`; both still restore) |
| `logs\audit-YYYYMM.log` | One JSON line per deletion, refusal and restore. It cannot be turned off. |
| `settings.json` | Restore point, dry run, deep scan, backups and update settings |

Undo in History puts back what Wipe itself removed. It cannot reinstall an app; use the
System Restore point for that.

Windows allows one restore point every 24 hours by default. If one already exists, Windows
reuses it, and Wipe says so in the summary instead of claiming a new one.

## Requirements

- Windows 10 (1809 or later) or Windows 11, 64-bit
- [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), included with
  Windows 11 and installed automatically by the Wipe installer when missing

Wipe asks for administrator rights when it starts, because removing machine-wide apps,
services and `HKLM` keys requires them.

> **SmartScreen warning:** the installer is not code-signed unless a code-signing
> certificate is added to the release pipeline. Until then, Windows SmartScreen may show
> "Windows protected your PC" on first run. Choose **More info → Run anyway** if you
> trust the download.

## Development

You need:

- [Node.js](https://nodejs.org/) (LTS or newer)
- [Rust](https://rustup.rs/) (stable, `x86_64-pc-windows-msvc`)
- Visual Studio Build Tools with the **Desktop development with C++** workload

```powershell
npm install
npm run tauri dev
```

Debug builds run with your normal rights, so they work from any terminal. To test
removing machine-wide items, start the terminal as administrator. Release builds always
ask for administrator rights.

| Command | What it does |
| --- | --- |
| `npm run tauri dev` | Run the app with hot reload |
| `npm run tauri build` | Build the NSIS installer into `src-tauri/target/release/bundle/` |
| `npm run lint` | ESLint |
| `npm run build` | Type-check and build the frontend |
| `cargo test` (in `src-tauri/`) | Rust unit tests |
| `cargo test -- --ignored --test-threads=1` (in `src-tauri/`) | Also run the tests that touch this machine: app detection, a full uninstall of throwaway HKCU entries, a leftover scan and cleanup of throwaway AppData folders and HKCU keys, and System Restore |
| `cargo clippy --all-targets` (in `src-tauri/`) | Rust lints |

CI runs lint, build, Clippy and tests on every push and pull request.

## Project layout

```
src/                React + TypeScript frontend
  app/              App shell, routes, pages
  components/       Shared UI: title bar, sidebar, icons
  features/         One folder per screen (apps, review, history, settings, ...)
  lib/              Typed backend calls (ipc.ts), spring presets, theme
  styles/           Tailwind entry and design tokens
src-tauri/          Rust backend
  src/              Commands and system logic
  manifests/        Windows app manifests (admin for release, normal for debug)
  capabilities/     Tauri permissions for the window
scripts/            Release helpers: npm run release, version sync, release notes
.github/workflows/  CI and release pipelines
```

## Releasing

Releases are built by [`.github/workflows/release.yml`](.github/workflows/release.yml)
when a `v*` tag is pushed. It checks the version, runs lint, build, Clippy and tests,
builds the NSIS installer, signs the update, and uploads everything (with `latest.json`,
which installed copies of Wipe read to find updates) to a **draft** release. Nothing
reaches users until you publish the draft.

Wipe installs an update only when its signature matches the public key built into the
app. Unsigned or tampered updates are refused, and a build without a public key never
installs any update.

### One-time setup: the update signing key

1. Generate the key pair on your own machine, from the project folder (that's where `npx`
   finds the Tauri CLI). Choose a strong password when asked:

   ```powershell
   npx tauri signer generate -w "$env:USERPROFILE\.tauri\wipe.key"
   ```

   This writes the private key to `wipe.key` and the public key to `wipe.key.pub`. Keep
   both outside the repo. `.gitignore` also ignores `*.key` and `.tauri/` in case one
   lands here by mistake. **Never commit the private key.**

2. Back up the private key file and its password somewhere safe, such as a password
   manager.

   > [!WARNING]
   > **If you lose the private key or its password, installed copies of Wipe can no
   > longer update.** Every future update must be signed with this same key. A new key
   > means every user has to download and install Wipe again by hand.

3. In the GitHub repo, go to **Settings > Secrets and variables > Actions** and add two
   repository secrets:
   - `TAURI_SIGNING_PRIVATE_KEY`: the full contents of `wipe.key`.
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`: its password.

4. Paste the contents of `wipe.key.pub` (the public key, safe to share) into
   `plugins.updater.pubkey` in [`src-tauri/tauri.conf.json`](src-tauri/tauri.conf.json)
   and commit it. The release workflow fails while this is empty.

### Each release

1. Write the release notes under `## [Unreleased]` in [CHANGELOG.md](CHANGELOG.md). They
   become the notes on GitHub and in Wipe's update sheet.

2. Run the checks (`npm run lint`, `npm run build`, then `cargo clippy` and `cargo test` in
   `src-tauri`) and commit everything.

3. Prepare the release:

   ```powershell
   npm run release 0.2.0
   ```

   This sets the version in package.json, package-lock.json, Cargo.toml and Cargo.lock
   (`tauri.conf.json` reads package.json), renames `[Unreleased]` to `[0.2.0] - <today>`
   with a new empty `[Unreleased]` above it, commits, and creates the tag `v0.2.0`. It
   refuses to run with uncommitted changes, an empty `[Unreleased]` section, a version
   that isn't newer, or a tag that already exists. It never pushes.

4. Push the commit and the tag. This starts the release workflow:

   ```powershell
   git push origin main v0.2.0
   ```

5. When the workflow finishes, open the draft under **Releases**, check the installer
   and notes, and click **Publish**.

6. Check the update on an older install: on a PC with the previous version of Wipe,
   open **Settings > Updates > Check now** (the automatic check runs at most once a
   day). The update sheet should show the new version and its notes; **Install and
   restart** should download it, install it and reopen Wipe at the new version.

Version numbers only go up: Wipe refuses to "update" to an older or equal version.
`npm run version:set -- 0.2.0` and `npm run version:check -- 0.2.0` are also there if you
need to set or check the version by hand.

## License

[MIT](LICENSE)
