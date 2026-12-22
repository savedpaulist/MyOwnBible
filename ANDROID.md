# Android build

MyOwnBible uses GPUI Kit directly on Android through `gpui-mobile`; there is no
WebView or WASM layer. The desktop executable remains unchanged. Android loads
the `bibleown_android` Rust `cdylib` from a `NativeActivity`.

## Requirements on Windows

- Full JDK 17 or newer (`java` and `jlink`; the bundled RustRover JBR is not enough)
- Android SDK platform 35 and Build Tools 35.0.0
- Android NDK 27.2.12479018
- `cargo-ndk`
- Rust targets `aarch64-linux-android` and optionally `x86_64-linux-android`

Set `JAVA_HOME`, `ANDROID_HOME`, and `ANDROID_NDK_HOME`, then build a phone APK:

```powershell
.\scripts\build-android.ps1 -Profile debug -Abi arm64-v8a
```

The debug APK remains Android-debuggable, but its Rust code uses the
`android-dev` profile (`opt-level = 2`, stripped debug information) so touch
scrolling and text layout can be evaluated at realistic speed.

The APK is written to `dist/MyOwnBible-debug-arm64-v8a.apk`. Add `-Install` to
install it on a connected device with USB debugging enabled. Use `x86_64` for
an Intel/AMD Android emulator.

To keep an installed release and its data intact while profiling, build the
debug app with a separate application ID in PowerShell:

```powershell
$env:ORG_GRADLE_PROJECT_bibleSideBySide = "true"
try {
    .\scripts\build-android.ps1 -Profile debug -Abi arm64-v8a
} finally {
    Remove-Item Env:ORG_GRADLE_PROJECT_bibleSideBySide
}
```

This writes the same debug APK filename. The package is
`com.bibleown.mobile.debug` and has its own settings and modules. For frame
timings, select the SurfaceFlinger layer with this exact package and the
current process ID. Use the actual presentation timestamps (second column
of `--latency`), ignoring zero and pending values. Compare slow drags and
flings separately and record `adb shell dumpsys meminfo com.bibleown.mobile.debug`
after the same sequence of gestures.

## Release builds

On Windows, run `./scripts/init-android-signing.ps1` once for a **new**
distribution identity with the JDK's keytool on PATH. Existing publishers
must reuse their original signing key. The script refuses to overwrite an
existing directory. It creates `$HOME/.android/MyOwnBible/release.p12`
and protects the password with Windows DPAPI in `release.dpapi`.
Back up the key and its password separately in secure storage. The DPAPI
file alone cannot restore access on another machine or Windows account.
Never commit signing credentials.

Gradle builds an unsigned release. The PowerShell script signs it using
Android SDK apksigner and verifies it before copying it into dist.

```powershell
.\scripts\build-android.ps1 -Profile release -Abi arm64-v8a
.\scripts\build-android.ps1 -Profile release -Abi arm64-v8a -EInk
```

Outputs: `dist/MyOwnBible-release-arm64-v8a.apk` and
`dist/MyOwnBible-E-ink-release-arm64-v8a.apk`. The application label is
MyOwnBible. Both packages share the same application ID and release key.
Before migrating from a debug-signed APK, export all user data outside
the app, uninstall the old APK, install the new one and import the backup.

