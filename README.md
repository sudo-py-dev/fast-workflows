<div align="center">
  <img src="ui/assets/fast-workflows.svg" width="96" alt="Fast Workflows app icon">
  <h1>Fast Workflows</h1>
  <p><strong>Open everything for a task with one click.</strong></p>
  <p>Save the apps, files, folders, and websites you use together, then reopen them from one desktop workspace.<br>Free, open source, for Windows, macOS and Linux, in English and Hebrew.</p>

[**Download**](#install) · [Create a workspace](#create-and-launch-a-workspace) · [Capture what's open](#capture-whats-open) · [Build from source](#build-from-source)

[![Latest release](https://img.shields.io/github/v/release/sudo-py-dev/fast-workflows?color=3584e4)](https://github.com/sudo-py-dev/fast-workflows/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/sudo-py-dev/fast-workflows/total?color=26a269)](https://github.com/sudo-py-dev/fast-workflows/releases)
[![Desktop checks](https://github.com/sudo-py-dev/fast-workflows/actions/workflows/build.yml/badge.svg?branch=main)](https://github.com/sudo-py-dev/fast-workflows/actions/workflows/build.yml)
[![CodeQL](https://github.com/sudo-py-dev/fast-workflows/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/sudo-py-dev/fast-workflows/actions/workflows/codeql.yml)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-5e5c64)](#install)
[![License: MIT](https://img.shields.io/badge/license-MIT-9141ac)](LICENSE)

[Download Fast Workflows](https://github.com/sudo-py-dev/fast-workflows/releases/latest)

</div>

![Fast Workflows demo showing how to select two items from a workspace, launch them, and review the results](docs/media/fast-workflows-launch.gif)

## Install

Pick the installer for your system from the [Releases page](https://github.com/sudo-py-dev/fast-workflows/releases).

| Platform | Installer | How to install |
| --- | --- | --- |
| Windows x64 | `-windows-x64-setup.exe` | Run the setup program. |
| macOS, Apple silicon and Intel | `-macos-universal.dmg` | Open the disk image and drag **Fast Workflows** into **Applications**. |
| Debian and Ubuntu, amd64 | `_amd64.deb` | Open the package with your software installer or run `sudo apt install ./<package-name>.deb`, replacing the placeholder with the downloaded filename. |

Each installer has a matching `.minisig` file. To verify a download, keep both files together and follow the Minisign instructions in the release notes. Releases also include a `SHA256SUMS` file. The [release public key](packaging/release-key.pub) is included in this repository.

### Update the app

Open **Settings → Updates → Check now** to check for a newer stable release. Enable **Automatic updates** to check shortly after launch and once a day while the app is running. Automatic mode downloads the update in the background and offers it once verification succeeds.

Choose **Open installer** to continue through your operating system’s installer, or **Later** to keep working. Downloads are checked against the release checksum and a Minisign signature tied to the exact version and platform. Windows uses the setup program, macOS opens the disk image, and Debian-based Linux opens the package with the system’s file handler.

## Create and launch a workspace

The workflows below describe the current source. Some controls may appear in a later installer.

1. Choose **New workspace** and name it, for example *Client review*.
2. Open **Add item** to add an installed app, a website link, a file, or a folder. Use **Copy from other workspaces** to reuse items you’ve saved before.
3. Choose **Launch** on the workspace card to open all its items. To open a subset, open **Details**, choose **Launch…**, and check the items you want. Use **Open** on an item’s row to open it individually.

In **Details**, use an item’s **…** menu to edit its name, description, or supported **Open with** preference, or to move it up or down. The trash button removes the saved entry from the workspace. Use **Workspace settings** to rename the workspace or add a description you can search for from Home.

**Skip what is already open** is on by default. Fast Workflows skips apps, folders, and links it can detect as already open. When every selected item is unavailable, the launch results expand automatically and show each reason with an **Edit** action.

## Capture what’s open

Use **Capture** on Home when you’ve already opened the items you want to save.

1. Click the plus beside a found item to stage it. You can edit its name and description before saving.
2. Choose an **Existing workspace** or enter a name for a **New workspace**.
3. Review the Save count. Items already in the destination are marked and skipped by default. Enable **Also add items already in the workspace** to include them.

| Platform | What Capture can find |
| --- | --- |
| Windows | Running apps, File Explorer folders, and the active tab in supported Chromium browser windows. **Scan all browser tabs** also reads background tabs and may briefly switch tabs. |
| macOS | Running apps, Finder folders, and tabs in Safari and supported Chromium browsers. macOS may ask for Automation permission to read Finder windows and browser tabs. |
| Linux | Running desktop apps and tabs from saved Firefox and Chromium sessions in running browsers. |

Chromium capture supports Chrome, Chromium, Edge, Brave, and Vivaldi. Fast Workflows can read unencrypted Chromium session snapshots, so newly opened or changed tabs can take a moment to appear. Windows and macOS can also read tabs through their native integrations.

The installed-apps picker has its own **Capture selection** button. It adds every app shown by the current search, skipping apps already in the workspace. To choose individual apps, check their rows and use **Add**.

## Settings and local data

Open **Settings** on Home to choose English or Hebrew, switch between system, light, and dark appearance, or change how already-open items are handled.

Workspace entries are stored locally in `store.json`, with preferences in `settings.json` beside it. Find both through **Settings → Workspace data folder → Open folder**. To make a backup, close Fast Workflows and copy both files. Fast Workflows looks for workspace data and preferences from earlier StartApp installations when its own files are missing.

| Platform | Default data folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\fast-workflows` |
| macOS | `~/Library/Application Support/Fast Workflows` |
| Linux | `~/.local/share/fast-workflows`, or `$XDG_DATA_HOME/fast-workflows` when set to an absolute path |

## Build from source

Fast Workflows uses Rust 1.95 or newer and Slint. On Debian or Ubuntu, install the native build dependencies first.

```sh
sudo apt install build-essential pkg-config libfontconfig1-dev
```

Clone the repository, then build or test from its root.

```sh
git clone https://github.com/sudo-py-dev/fast-workflows.git
cd fast-workflows
cargo run --locked
cargo test --locked
cargo build --locked --release
```

## Development and security

Every pull request and push to `main` runs the [Desktop checks](.github/workflows/build.yml) on Windows, macOS and Linux (formatting, tests and Clippy) and the [translation coverage check](.github/workflows/localization.yml). [CodeQL](.github/workflows/codeql.yml) scans the Rust code and the workflows weekly and on every pull request, and [Dependabot](.github/dependabot.yml) proposes weekly updates for Cargo dependencies and GitHub Actions.

## Support and license

[Report a problem](https://github.com/sudo-py-dev/fast-workflows/issues/new) with your operating system, app version, steps to reproduce, and any error message shown.

Fast Workflows is open source under the [MIT license](LICENSE).
