#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/.."
if [[ "$(uname -s)" != Darwin ]]; then
    printf '%s\n' 'Building Ricochet.app requires macOS and the Xcode SDK.' >&2
    exit 1
fi
export MACOSX_DEPLOYMENT_TARGET=14.0
targets=(x86_64-apple-darwin aarch64-apple-darwin)
version=$(awk -F '"' '/^\[workspace.package\]/ {package=1} package && /^version *=/ {print $2; exit}' Cargo.toml)
test -n "$version"
mkdir -p dist
stage=$(mktemp -d "$PWD/dist/.bundle.XXXXXXXX")
mount="$stage/mounted"
detach() {
    if [[ -n "${mounted:-}" ]]; then
        hdiutil detach "$mount" -quiet || return 1
        mounted=
    fi
}
cleanup() {
    detach || return 1
    if [[ "$stage" == "$PWD/dist/.bundle."???????? && ! -L "$stage" ]]; then
        find "$stage" -depth -delete
    fi
}
trap cleanup EXIT
export RICOCHET_ICONSET="$stage/Ricochet.iconset"
cargo build --locked --release --package ricochet --bin ricochet --target-dir target \
    --target "${targets[0]}" --target "${targets[1]}"
app="$stage/volume/Ricochet.app"
bin="$app/Contents/MacOS/Ricochet"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$mount"
iconutil -c icns -o "$app/Contents/Resources/Ricochet.icns" "$RICOCHET_ICONSET"
xcrun lipo -create "target/${targets[0]}/release/ricochet" \
    "target/${targets[1]}/release/ricochet" -output "$bin"
chmod 755 "$bin"
xcrun lipo "$bin" -verify_arch x86_64 arm64
ln -s /Applications "$stage/volume/Applications"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>Ricochet</string>
  <key>CFBundleIconFile</key><string>Ricochet.icns</string>
  <key>CFBundleIdentifier</key><string>dev.ricochet.studio</string>
  <key>CFBundleName</key><string>Ricochet</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>CFBundleDevelopmentRegion</key><string>en-US</string>
  <key>CFBundleLocalizations</key><array><string>en-US</string><string>zh-Hans</string></array>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict --all-architectures "$app"

image="Ricochet-${version}-universal.dmg"
hdiutil create -volname Ricochet -format UDZO -fs HFS+ \
    -srcfolder "$stage/volume" "$stage/$image"
hdiutil verify -quiet "$stage/$image"
hdiutil attach -quiet -readonly -nobrowse -noautoopen -mountpoint "$mount" "$stage/$image"
mounted=1
codesign --verify --strict --all-architectures "$mount/Ricochet.app"
test -s "$mount/Ricochet.app/Contents/Resources/Ricochet.icns"
xcrun lipo "$mount/Ricochet.app/Contents/MacOS/Ricochet" -archs
[[ $(readlink "$mount/Applications") == /Applications ]]
detach
mv -f "$stage/$image" "dist/$image"
shasum -a 256 "dist/$image"
