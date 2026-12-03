# Wipe

Uninstall Windows apps and remove every trace they leave behind.

Wipe lists every installed app (desktop, Microsoft Store and portable), runs the app's own
uninstaller, then scans the registry and the disk for leftovers. You review everything it
found, grouped and labelled by confidence, and Wipe removes only what you check. Every
uninstall is backed up and can be undone from the History screen.

> **Status:** early development. Stages 1 to 4 of 6 (scaffold, CI, app detection, the
> apps list, uninstalling, History and the leftover scanner) are done. Auto-update is
> still being built. See [CHANGELOG.md](CHANGELOG.md).

## Features

- **Finds everything:** registry uninstall entries (64-bit, 32-bit and per-user), Store
  apps, and portable apps in Program Files and `%LOCALAPPDATA%`.
- **Cleans thoroughly:** after the app's own uninstaller, Wipe looks for what it left in
  Program Files, ProgramData, AppData, the registry (`HKCU` and `HKLM\SOFTWARE`) and Start
  Menu and Desktop shortcuts. Services, scheduled tasks and firewall rules are not
  scanned yet.
- **Safe by design:**
  - Leftovers are matched by install folder, exact app name or publisher-and-app name.
    Partial matches on short, common or shared names are never made.
  - Each item is labelled **Safe**, **Likely** or **Risky**. Safe and Likely items are
    checked by default. Risky items (similar names, a vendor's whole folder, anything in
    your own folders) start unchecked and need an extra confirmation.
  - Files in use by a running program are skipped, never half deleted.
  - `C:\Windows`, `HKLM\SYSTEM` and Microsoft/Windows component keys are never touched,
    and neither is anything another installed app still uses.
  - A System Restore point and a backup (`.reg` files plus a zip) are made before
    anything is removed. Every deletion is logged.
  - Dry-run mode shows what would be removed without removing it.
- **Feels native:** a design in the spirit of macOS, with Mica, spring animations, and
  light and dark mode that follow Windows.
- **Updates itself** from GitHub Releases, with signed updates only.

## Where Wipe keeps its data

Everything lives in `%APPDATA%\Wipe`:

| Path | What it holds |
| --- | --- |
| `backups\<app>-<timestamp>\` | One folder per uninstall: `manifest.json` (shown in History), `registry\*.reg` and `files\*.zip` backups of everything Wipe removed |
| `logs\audit-YYYYMM.log` | One JSON line per deletion, refusal and restore. It cannot be turned off. |
| `settings.json` | Restore point and dry-run settings |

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
.github/workflows/  CI and release pipelines
```

## Releasing

The release process (updater signing keys, GitHub secrets, version bumps and tags) will be
documented here when the release pipeline lands in stage 5.

## License

[MIT](LICENSE)
