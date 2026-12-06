# Changelog

All notable changes to Wipe are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.4.1] - 2026-12-06

### Added

- Before an uninstall, Wipe checks whether the app is open (any program running from
  its folder, such as a background process) and says so. "Close and uninstall" closes it
  first: windows are asked to close so you can save, background programs are ended.

### Fixed

- Removing a folder that a running program was started from no longer fails part way
  with "access is denied": Wipe now sees the program before touching anything and names
  it.

## [0.4.0] - 2026-12-03

### Added

- Portable apps can be uninstalled: Wipe removes their folder. It is moved into the
  backup in one step (packed when it is on another drive), so Undo puts it back.
- History can look for leftovers of apps uninstalled earlier: a search button on each
  entry, and "Scan all for leftovers" for every uninstalled app at once. Each app's
  leftovers are cleaned in its own entry, so Undo works per app. An app installed again
  since is not scanned.
- "Find by name" looks for the leftovers of an app that isn't in Apps or History (removed
  outside Wipe). A search in Apps with no results offers it too. Names that are too short
  or common, or that belong to an installed app, are refused.

### Changed

- The app and taskbar icon is the Wipe mark instead of the default Tauri logo.

### Fixed

- With "After an uninstall" set to Never (formerly Delete), Wipe no longer backs up
  everything first only to delete it, and the History entry stays. Nothing is backed up,
  History lists what was removed, and the setting says it can't be undone.
- Deleting a backup when asked keeps the History entry (without Undo) instead of
  removing it. If part of a moved folder can't be deleted, the entry loses Undo for it
  rather than offering to put back half a folder.
- Undo says how many items had no backup and stay removed, and History counts only
  backed-up items as backed up.
- A folder reached through a junction to another drive is packed into the backup
  instead of moved, like any other folder on another drive.
- History doesn't scan an app for leftovers when it is installed again under the same
  entry, even if its old uninstall status said otherwise.
- "Find by name" also refuses part of an installed app's name ("Code" while Visual
  Studio Code is installed), and an Apps search that only filters hide no longer offers
  it.

## [0.3.1] - 2026-12-03

### Added

- The leftover scan finds the app's event log sources
  (`HKLM\SYSTEM\CurrentControlSet\Services\EventLog\<log>\<source>`) whose message
  files are in its folders, as advanced uninstallers do. Only that one source key is
  removed; sources of Windows and Microsoft programs, logs and the rest of
  `HKLM\SYSTEM` are never touched.

## [0.3.0] - 2026-12-03

### Added

- The leftover scan now finds what Windows recorded about the app, the way advanced
  uninstallers do: startup entries (Run, RunOnce and their on/off switches), App Paths,
  SharedDLLs, Windows Installer folders, MuiCache, compatibility settings, taskbar
  usage records, COM classes with their ProgIDs, AppIDs and type libraries, file types
  and "Open with" entries, Windows Installer product records, services, scheduled tasks
  and firewall rules. Anything that points into the app's folders is Safe.
- Single registry values, services, scheduled tasks and firewall rules can be removed,
  backed up and restored from History like folders and keys.
- Deep scan, off by default (Settings > Leftover scan, or "Scan deeper" on the review
  screen): searches every value under the user's and the machine's `SOFTWARE`, keys and
  folders one level deeper, `%TEMP%` and Public, and Windows Installer file records whose
  file is gone. What only it finds is Likely or Risky.
- Locked registry keys: running as administrator, Wipe turns on the backup, restore and
  take-ownership privileges, takes ownership of a key that still refuses, then backs it
  up and removes it. Only keys the safety rules allow.

### Changed

- The safety rules allow removing one entry of a shared key (an app's CLSID, App Paths
  or Installer record) and refuse drivers, Windows services, `\Microsoft\` tasks and
  anything that points into another installed app's folder.

## [0.2.1] - 2026-12-03

### Added

- The cleanup summary lists what was removed (biggest first): each folder, shortcut and
  registry key, with where it was and its size, next to the "Not removed" list.

### Fixed

- Uninstalling a Steam game no longer loads forever. Steam's `steam://uninstall/...`
  command is now opened the way a click would, as your normal user, and Wipe waits for
  the game to be removed instead of waiting for Steam to close (it never does). The
  same goes for other launchers that use such links, like Ubisoft Connect. The sheet
  says to confirm in Steam.
- An uninstaller that leaves a program running (a browser page it opened, a launcher)
  no longer keeps Wipe waiting: once the app is gone, Wipe waits 10 more seconds and
  moves on.

## [0.2.0] - 2026-12-03

### Added

- Delete History: each entry has a delete button, and "Delete all" clears every entry
  and its backup. Both say how much space they free and that the uninstalls can no
  longer be undone.
- After an uninstall that made a backup, Wipe asks whether to keep it in History (for
  Undo) or delete it, and says how much disk space it uses. Closing the sheet keeps it.
- Settings › History and backups › After an uninstall: Ask (default), Keep (always keep
  the backup in History) or Delete (delete the backup and the History entry when you
  finish, so there is no History and no Undo).

### Changed

- Backups are much smaller. Each file or folder becomes one solid zstd archive
  (`.tar.zst`, level 19, or level 12 above 512 MB to stay fast) and each registry key a
  compressed `.reg.zst`. On real app folders the backups came out 28 to 59% smaller
  than before (Git: 167 MB to 68 MB). Undo restores them, original modified times
  included, and still restores backups made by 0.1.0.
- The restore point setting is now called "Create a System Restore point before
  uninstalling" and says that turning it off skips System Restore.

## [0.1.0] - 2026-12-03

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
- Leftover scan after each uninstall: the install folder, folders named after the app or
  its publisher in Program Files, ProgramData, AppData and your own folders, settings
  keys in `HKCU` and `HKLM\SOFTWARE`, the app's leftover entry, broken Start Menu and
  Desktop shortcuts, and a Store app's data folder.
- Review screen grouped into Safe, Likely and Risky. Safe and Likely start checked;
  checking a Risky item asks first. Each row shows the path, size, why Wipe thinks it
  belonged to the app, and a button to show it in File Explorer or Registry Editor.
- Cleanup asks first when more than 2 GB would be backed up, and ends with a summary of
  the space freed and anything not removed, with the reason.
- Dry run also scans and reviews, then simulates the removal.
- Safety rules: a vendor's folder or key is refused while anything else from that vendor
  is installed; anything named after another installed app, Microsoft or Windows folders,
  and Wipe's own data are never removed; files in use are skipped before anything is
  deleted.
- Auto-update from GitHub Releases. Wipe checks quietly a few seconds after it starts, at
  most once a day (can be turned off in Settings), shows an "Update available" button in
  the title bar, and an update sheet with the release notes, a download progress ring
  and "Install and restart". Settings also has "Check now". A failed check (offline,
  rate-limited, bad signature) shows a short toast and nothing else.
- Only updates signed with Wipe's own key are installed; unsigned, tampered or older
  versions are refused. A build without a signing key never installs updates.
- Release pipeline: pushing a `v*` tag checks the version, runs every check, builds the
  signed installer and creates a draft GitHub release with notes from this changelog.
- `npm run release X.Y.Z` sets the version in every file (including Cargo.lock), dates
  the changelog section, commits and tags. It never pushes.
- Animation polish: the Uninstall button morphs into a progress ring, then into the scan
  radar and the final checkmark; the scan shows live counters of places checked and
  possible leftovers; sheets grow out of the button that opened them over a blurred
  backdrop; space freed and app totals count up; toasts slide in at the bottom right.
  Reduced motion is respected.
- Running without administrator rights (as in `npm run tauri dev`): leftovers that
  Windows protects, such as `HKLM` keys and Program Files folders, are found before
  anything is touched, shown greyed out with "Needs administrator rights" and left
  unchecked, instead of failing at the end with "Access is denied". The uninstall sheet
  says when Wipe is not running as administrator, and Undo explains the same.

### Changed

- Undo in History also restores items whose removal failed part way.
