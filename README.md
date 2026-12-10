<div align="center">
  <img src="ui/assets/fast-workflows.svg" width="96" alt="Fast Workflows app icon">
  <h1>Fast Workflows</h1>
  <p><strong>Open everything for a task with one click.</strong></p>
  <p>Save the apps, files, folders and websites you use together, then reopen them from one workspace.<br>Free, open source, for Windows, macOS and Linux, in English, Hebrew and Arabic.</p>

[**Download Fast Workflows**](#install) · [Website](https://sudopydev.vercel.app/tool/fast-workflows) · [Create a workspace](#create-a-workspace) · [Capture what's open](#capture-whats-open) · [Build it yourself](#build-it-yourself)

[![Latest release](https://img.shields.io/github/v/release/sudo-py-dev/fast-workflows?color=3584e4)](https://github.com/sudo-py-dev/fast-workflows/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-9141ac)](#license)

<a href="https://slint.dev/"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" width="125" alt="Made with Slint"></a>

</div>

![Fast Workflows demo: capture open apps, folders and tabs into a workspace, then reopen it from Home](docs/media/fast-workflows-launch.gif)

## Install

Get the file for your computer from the **[latest release](https://github.com/sudo-py-dev/fast-workflows/releases/latest)**:

| Computer | File | Then |
| --- | --- | --- |
| **Windows** (64-bit) | `…-windows-x64-setup.exe` | Run it and follow the steps. |
| **macOS** (Intel or Apple silicon) | `…-macos-universal.dmg` | Open it and drag Fast Workflows to Applications. |
| **Ubuntu / Debian** (amd64) | `…_amd64.deb` | Double-click it, or run `sudo apt install ./fast-workflows_*_amd64.deb` |

Every file has a `.minisig` signature, and releases include `SHA256SUMS`. The [public key](packaging/release-key.pub) is in this repository.

Updates: **Settings → Updates → Check now**, or turn on **Automatic updates**. Downloads are checked against the release checksum and signature before they are offered.

## Create a workspace

1. Choose **New workspace** and name it.
2. Click **Add item** to add an app, website, file or folder.
3. Click the play button on the workspace to open everything, or **Launch…** to pick some items.

**Skip what is already open** is on by default.

## Capture what's open

Open what you need, then use **Capture** on Home. Check the items, pick a workspace under **Save to** (or make a new one) and save. Items already in the workspace are skipped.

| System | What Capture finds |
| --- | --- |
| **Windows** | Running apps, File Explorer folders, tabs in Chromium browsers. |
| **macOS** | Running apps, Finder folders, tabs in Safari and Chromium browsers. macOS may ask for Automation permission. |
| **Linux** | Running apps and tabs from Firefox and Chromium sessions. |

## Settings and data

**Settings** has language (English, Hebrew or Arabic), light or dark mode, and how open items are handled. Workspaces are saved on your computer in `store.json`, with `settings.json` beside it. **Settings → Workspace data folder → Open folder** shows where. To back up, close the app and copy both files. If settings fail to load, use the path in the error to set the file aside or restore your backup, then select **Retry**.

## Build it yourself

Rust 1.95 or newer and Slint. On Debian or Ubuntu, first run `sudo apt install build-essential pkg-config libfontconfig1-dev`.

```sh
git clone https://github.com/sudo-py-dev/fast-workflows.git
cd fast-workflows
cargo run --locked
cargo test --locked
```

[Report a problem](https://github.com/sudo-py-dev/fast-workflows/issues/new) with your system, app version and steps to reproduce.

[Changelog](CHANGELOG.md) · [Report a security issue](SECURITY.md) · [Release checks](docs/releasing.md)

## License

[MIT](LICENSE).
