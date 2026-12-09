# Release verification

Run formatting, locked workspace tests, strict Clippy, dependency checks and catalog coverage before tagging. On Linux with `slint-tr-extractor` 1.19.0 installed:

```sh
cargo fmt --all -- --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo deny check advisories bans licenses sources
cargo run --locked -p fast-workflows-i18n -- --check
```

## Signed macOS builds

Set `MACOS_SIGN_IDENTITY` to the Developer ID Application identity and `APPLE_TEAM_ID` to the team ID as repository variables. Configure these Actions secrets in GitHub:

- `MACOS_CERTIFICATE` contains the base64-encoded Developer ID Application certificate and private key exported as a password-protected `.p12`.
- `MACOS_CERTIFICATE_PASSWORD` unlocks that export.
- `APPLE_ID` and `APPLE_APP_PASSWORD` authenticate to Apple's notary service using an app-specific password.
- `FAST_WORKFLOWS_SIGNING_KEY` signs all installers with Minisign. Keep a protected offline backup of the signing key.

If none of the six Apple settings (`MACOS_SIGN_IDENTITY`, `APPLE_TEAM_ID`, `MACOS_CERTIFICATE`, `MACOS_CERTIFICATE_PASSWORD`, `APPLE_ID`, `APPLE_APP_PASSWORD`) exist, tagged macOS builds produce an ad-hoc signed disk image that is not notarized. macOS Gatekeeper can block the first launch of such an app; the user then has to allow it under System Settings, Privacy & Security, Open Anyway, as described in [Apple's instructions](https://support.apple.com/en-us/102445). If only some of the six Apple settings exist, the build fails. Publishing still requires `FAST_WORKFLOWS_SIGNING_KEY`, with or without the Apple settings. Otherwise, tagged macOS builds sign with the hardened runtime, submit the disk image for notarization, and validate the stapled ticket before upload. A branch build produces an ad-hoc-signed test image. See [Apple’s notarization guide](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution).

## Installer and rollback checks

- Verify the checksum and the detached signature of each installer using the public key linked in the release notes. Confirm that the macOS image opens and the app starts with Gatekeeper enabled.
- On Linux, Windows and macOS test a fresh install, an upgrade from the prior stable build with saved workspace data, and uninstall. Create, capture, launch and reopen workspaces. Create two shortcuts with the same workspace name and check that each launches its own workspace.
- Check Hebrew and Arabic layout, mixed-direction filenames, keyboard navigation and screen-reader labels. Test save and reopen with a large workspace, a second instance, and interrupted writes.
- Before upgrading, close the app and copy `store.json` and `settings.json` to a separate folder. To roll back, turn off automatic updates, quit the app, reinstall the previous signed version and restore the copied files if needed. Reopen and confirm that the saved workspaces are intact.
- Confirm the Slint badge is visible on the public [README](../README.md), as required by [Slint’s attribution terms](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md#2-license-conditions---attribution).
