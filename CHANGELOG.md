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
