# Changelog

## Unreleased

## 0.3.1

- Fixes the release build: macOS builds no longer fail when Apple signing is not configured. Version 0.3.0 was tagged but never published.

## 0.3.0

- Added Arabic translations and right-to-left layout support.
- Desktop shortcuts use unique filenames so they preserve existing shortcuts.
- Oversized workspace and settings files are rejected. Unreadable or invalid settings display an error and are preserved for recovery.
- Desktop shortcuts use the app icon on Linux, macOS and Windows.
- Releases require passing desktop and dependency checks. Tagged macOS builds are signed and notarized when Apple signing settings are configured, and otherwise produce an ad-hoc signed disk image.

## 0.2.0

- Added signed updates and desktop shortcuts for workspaces.
- Combined capture into one checklist and added workspace actions on Home.
- Improved the installed-app picker, workspace cards, and empty states.

[0.3.1 release notes](https://github.com/sudo-py-dev/fast-workflows/releases/tag/v0.3.1) · [0.3.0 release notes](https://github.com/sudo-py-dev/fast-workflows/releases/tag/v0.3.0) · [0.2.0 release notes](https://github.com/sudo-py-dev/fast-workflows/releases/tag/v0.2.0) · [0.1.0 release notes](https://github.com/sudo-py-dev/fast-workflows/releases/tag/v0.1.0)
