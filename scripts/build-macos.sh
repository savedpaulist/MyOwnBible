#!/bin/sh
set -eu

bundle=false
dmg=false
target=""

# Script-specific switches must precede ordinary Cargo arguments.
while [ "$#" -gt 0 ]; do
  case "$1" in
    --dmg)
      dmg=true
      bundle=true
      shift
      ;;
    --bundle)
      bundle=true
      shift
      ;;
    --intel-catalina)
      target="x86_64-apple-darwin"
      shift
      ;;
    *)
      break
      ;;
  esac
done

system_version="$(sw_vers -productVersion)"
major="${system_version%%.*}"
rest="${system_version#*.}"
minor="${rest%%.*}"

if [ "$major" -lt 10 ] || { [ "$major" -eq 10 ] && [ "$minor" -lt 15 ]; }; then
  echo "MyOwnBible requires macOS 10.15 Catalina or newer (found $system_version)." >&2
  exit 1
fi

host_arch="$(uname -m)"
minimum=11.0
name=MyOwnBible
if [ -n "$target" ] || [ "$host_arch" = x86_64 ]; then
  minimum=10.15
  name=MyOwnBible-Catalina
  export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-C link-arg=-mmacosx-version-min=$minimum"
fi
export MACOSX_DEPLOYMENT_TARGET="$minimum"

if [ -n "$target" ] && ! rustup target list --installed | grep -qx "$target"; then
  echo "Installing the Rust target required for an Intel Catalina build: $target"
  rustup target add "$target"
fi

release=false
for argument in "$@"; do
  if [ "$argument" = "--release" ]; then
    release=true
  fi
done

if [ "$dmg" = true ] && [ "$release" != true ]; then
  set -- --release "$@"
  release=true
fi

if [ -n "$target" ]; then
  echo "Building an Intel x86_64 application for macOS 10.15 Catalina."
  cargo build --config "env.MACOSX_DEPLOYMENT_TARGET.value=\"$minimum\"" --target "$target" "$@"
  output_root="target/$target"
  bundle_arch="x86_64"
else
  echo "Building for this Mac ($host_arch) with a macOS $minimum deployment target."
  if [ "$host_arch" = "arm64" ]; then
    echo "Note: this build will not run on an Intel Catalina Mac. Use --intel-catalina for that."
  fi
  cargo build --config "env.MACOSX_DEPLOYMENT_TARGET.value=\"$minimum\"" "$@"
  output_root="target"
  bundle_arch="$host_arch"
fi

if [ "$bundle" != true ]; then
  exit 0
fi

if [ "$release" = true ]; then
  profile="release"
else
  profile="debug"
fi

binary="$output_root/$profile/MyOwnBible"
bundle_root="$output_root/$profile/bundle/osx"
app="$bundle_root/$name.app"
contents="$app/Contents"

if [ ! -f "$binary" ]; then
  echo "Built binary not found: $binary" >&2
  exit 1
fi

binary_minos="$({
  otool -l "$binary" | awk '
    $1 == "cmd" && $2 == "LC_BUILD_VERSION" { build = 1; legacy = 0; next }
    $1 == "cmd" && $2 == "LC_VERSION_MIN_MACOSX" { legacy = 1; build = 0; next }
    build && $1 == "minos" { print $2; exit }
    legacy && $1 == "version" { print $2; exit }
  '
} || true)"

if [ -z "$binary_minos" ]; then
  echo "Cannot determine the Mach-O minimum macOS version for $binary." >&2
  exit 1
fi

case "$binary_minos" in
  "$minimum"|"$minimum".0) ;;
  *)
    echo "Expected macOS $minimum, found $binary_minos in $binary." >&2
    exit 1
    ;;
esac
lipo "$binary" -verify_arch "$bundle_arch"

rm -rf "$app"
mkdir -p "$contents/MacOS" "$contents/Resources"
cp "$binary" "$contents/MacOS/MyOwnBible"
chmod 755 "$contents/MacOS/MyOwnBible"
cp "resources/branding/macos/mob.icns" "$contents/Resources/mob.icns"

cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>MyOwnBible</string>
  <key>CFBundleExecutable</key>
  <string>MyOwnBible</string>
  <key>CFBundleIconFile</key>
  <string>mob.icns</string>
  <key>CFBundleIdentifier</key>
  <string>com.bibleown.desktop</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>MyOwnBible</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>0.1.0</string>
  <key>CFBundleVersion</key>
  <string>1</string>
  <key>LSMinimumSystemVersion</key>
  <string>$minimum</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
PLIST

plist_minos="$(/usr/libexec/PlistBuddy -c 'Print :LSMinimumSystemVersion' "$contents/Info.plist")"
if [ "$plist_minos" != "$minimum" ]; then
  echo "Refusing to package: Info.plist minimum is $plist_minos, expected $minimum." >&2
  exit 1
fi

# Ad-hoc signing validates the locally transferred beta bundle. Public
# distribution still requires Developer ID signing and notarization.
if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$app"
fi

if [ "$dmg" = true ]; then
  codesign --verify --deep --strict "$app"
  mkdir -p dist
  work="$(mktemp -d dist/.dmg.XXXXXX)"
  trap 'rm -rf "$work"' EXIT
  mkdir "$work/image"
  ditto "$app" "$work/image/MyOwnBible.app"
  ln -s /Applications "$work/image/Applications"
  image="dist/MyOwnBible-macOS-$bundle_arch.dmg"
  hdiutil create -volname MyOwnBible -srcfolder "$work/image" -format UDZO "$work/new.dmg"
  hdiutil verify "$work/new.dmg"
  mv -f "$work/new.dmg" "$image"
  echo "Created $image"
  exit 0
fi

archive="$bundle_root/$name-$bundle_arch.zip"
rm -f "$archive"
ditto -c -k --sequesterRsrc --keepParent "$app" "$archive"

echo
echo "Application bundle created:"
echo "  $app"
echo "Transfer archive:"
echo "  $archive"
echo
echo "Open it in Finder. It does not launch a Terminal window."
echo "Verified Mach-O minimum: macOS $binary_minos"
echo "Verified Info.plist minimum: macOS $plist_minos"
if [ -n "$target" ]; then
  echo "This bundle is Intel x86_64 and is suitable for macOS 10.15 Catalina."
fi
