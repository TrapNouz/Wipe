# Changelog

All notable changes to Wipe are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Project scaffold: Tauri 2, React, TypeScript, Vite, Tailwind and Framer Motion.
- App window with a Mica backdrop (blur on Windows 10), a custom title bar, a sidebar and
  spring-animated page transitions.
- Light and dark mode that follow Windows, with a cross-fade when the setting changes.
- Settings page showing the version, administrator status and Windows build.
- Release builds request administrator rights; debug builds run with normal rights.
- CI on every push and pull request: lint, build, Clippy and Rust tests.
- App detection: registry uninstall entries (64-bit, 32-bit and per-user), Microsoft Store
  apps and portable apps, with duplicates merged into one entry.
- Each app shows its real icon, publisher, version, install date, size and location. Sizes
  are measured in the background and appear as they are ready.
- Apps list with search (Ctrl+F), sorting by name, size or date, and filters for Desktop,
  Store, Portable, Large and Recent apps. System components are hidden unless you turn
  them on.
- Detail panel for each app; its icon flies in from the list.
- Recently Installed, Large Apps and Store Apps pages.
- Uninstall: Wipe creates a System Restore point, runs the app's own uninstaller (or
  removes the Store package) and waits for every process it starts, then checks what is
  left. MSI apps are uninstalled with `msiexec /X`, never the repair screen.
- Uninstall sheet with live steps, "Stop waiting" for stuck uninstallers, "Check again"
  and a summary. Windows' 24-hour restore point limit is reported honestly.
- Leftover uninstall entries (folder gone, or uninstaller missing) can be removed, with a
  `.reg` backup first.
- History page listing every uninstall, with Undo for what Wipe removed and a link to the
  backup folder.
- Safety settings: restore point on or off, and dry run (shown as a badge in the title
  bar).
- One audited delete function with fixed safety rules: never `HKLM\SYSTEM`, Windows,
  Microsoft or shared keys, hive or vendor roots, system folders, or anything another
  installed app uses; user folders need a Risky confirmation. Every deletion is backed
  up and logged to `%APPDATA%\Wipe\logs`.
