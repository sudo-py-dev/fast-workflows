#!/usr/bin/env bash
# Packages target/release/fast-workflows into dist/ for Linux (tar.gz) or macOS (.app in a zip).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
binary="$root/target/release/fast-workflows"
dist="$root/dist"
arch="$(uname -m)"
[ -x "$binary" ] || { echo "Build first: cargo build --locked --release" >&2; exit 1; }
rm -rf "$dist" && mkdir -p "$dist"

case "$(uname -s)" in
Linux)
  name="fast-workflows-linux-$arch"
  stage="$dist/$name"
  install -Dm755 "$binary" "$stage/bin/fast-workflows"
  install -Dm644 "$root/packaging/linux/fast-workflows.desktop" "$stage/share/applications/fast-workflows.desktop"
  install -Dm644 "$root/ui/assets/fast-workflows.svg" "$stage/share/icons/hicolor/scalable/apps/fast-workflows.svg"
  install -Dm644 "$root/LICENSE" "$stage/LICENSE"
  install -Dm644 "$root/README.md" "$stage/README.md"
  archive="$name.tar.gz"
  tar -C "$dist" -czf "$dist/$archive" "$name"
  ;;
Darwin)
  name="fast-workflows-macos-$arch"
  app="$dist/Fast Workflows.app"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  cp "$binary" "$app/Contents/MacOS/fast-workflows"
  cp "$root/packaging/macos/Info.plist" "$app/Contents/Info.plist"
  cp "$root/packaging/macos/fast-workflows.icns" "$app/Contents/Resources/"
  # Ad-hoc signing lets Apple silicon run the bundle; it is not notarized.
  codesign --force --deep --sign - "$app"
  archive="$name.zip"
  (cd "$dist" && ditto -c -k --keepParent "Fast Workflows.app" "$archive")
  ;;
*)
  echo "Use the Windows packaging step in .github/workflows/ci.yml on Windows." >&2
  exit 1
  ;;
esac

(cd "$dist" && { command -v sha256sum >/dev/null && sha256sum "$archive" || shasum -a 256 "$archive"; } > "$archive.sha256")
echo "$dist/$archive"
