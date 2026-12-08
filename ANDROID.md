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

## Release builds

```powershell
.\scripts\build-android.ps1 -Profile release -Abi arm64-v8a
.\scripts\build-android.ps1 -Profile release -Abi arm64-v8a -EInk
```

Outputs: `dist/MyOwnBible-release-arm64-v8a.apk` and
`dist/MyOwnBible-E-ink-release-arm64-v8a.apk`. The application label is
MyOwnBible. The existing Android package ID and native library name are
preserved for update compatibility and access to existing user data.

