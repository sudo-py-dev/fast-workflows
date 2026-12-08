#!/usr/bin/env bash
# Build the universal macOS release on a Mac.
set -euo pipefail

cd "$(dirname "$0")/../.."
version="${1:?pass the release version}"
targets=(aarch64-apple-darwin x86_64-apple-darwin)
export MACOSX_DEPLOYMENT_TARGET=11.0
for target in "${targets[@]}"; do
  rustup target add "$target"
  cargo build --locked --release --target "$target"
done

staging="$(mktemp -d)"
trap 'rm -rf "$staging"' EXIT
app="$staging/Fast Workflows.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" dist
lipo -create -output "$app/Contents/MacOS/fast-workflows" \
  target/aarch64-apple-darwin/release/fast-workflows \
  target/x86_64-apple-darwin/release/fast-workflows
cp packaging/macos/fast-workflows.icns "$app/Contents/Resources/"
cp packaging/macos/Info.plist "$app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $version" \
  -c "Set :CFBundleVersion $version" "$app/Contents/Info.plist"
if [[ -n ${MACOS_SIGN_IDENTITY:-} ]]; then
  codesign --force --options runtime --timestamp --sign "$MACOS_SIGN_IDENTITY" --keychain "${MACOS_SIGN_KEYCHAIN:?}" "$app"
else
  codesign --force --sign - "$app"
fi
codesign --verify --strict "$app"
ln -s /Applications "$staging/Applications"
dmg="dist/fast-workflows-$version-macos-universal.dmg"
hdiutil create -volname "Fast Workflows $version" -srcfolder "$staging" -ov -format UDZO "$dmg"
if [[ -n ${MACOS_SIGN_IDENTITY:-} ]]; then
  codesign --timestamp --sign "$MACOS_SIGN_IDENTITY" --keychain "$MACOS_SIGN_KEYCHAIN" "$dmg"
  codesign --verify --strict "$dmg"
  xcrun notarytool submit "$dmg" --keychain "$MACOS_SIGN_KEYCHAIN" --keychain-profile fast-workflows --wait --timeout 20m
  xcrun stapler staple "$dmg"
  xcrun stapler validate "$dmg"
fi
hdiutil verify "$dmg"
