param(
    [ValidateSet("debug", "release")]
    [string]$Profile = "debug",
    [ValidateSet("arm64-v8a", "x86_64")]
    [string]$Abi = "arm64-v8a",
    [switch]$EInk,
    [switch]$Install
)

$ErrorActionPreference = "Stop"
$projectRoot = Split-Path -Parent $PSScriptRoot
$androidRoot = Join-Path $projectRoot "android"
$jniRoot = Join-Path $androidRoot "app\src\main\jniLibs"

function Test-FullJdk([string]$Path) {
    $Path -and
        (Test-Path -LiteralPath (Join-Path $Path "bin\java.exe")) -and
        (Test-Path -LiteralPath (Join-Path $Path "bin\jlink.exe"))
}

if (-not (Test-FullJdk $env:JAVA_HOME)) {
    $jdkCandidates = @()
    foreach ($jdkRoot in @(
        "C:\Program Files\Microsoft",
        "C:\Program Files\Eclipse Adoptium",
        "C:\Program Files\Java"
    )) {
        if (Test-Path -LiteralPath $jdkRoot) {
            $jdkCandidates += Get-ChildItem -LiteralPath $jdkRoot -Directory -ErrorAction SilentlyContinue |
                Select-Object -ExpandProperty FullName
        }
    }
    $env:JAVA_HOME = $jdkCandidates |
        Where-Object { Test-FullJdk $_ } |
        Sort-Object -Descending |
        Select-Object -First 1
}
if (-not (Test-FullJdk $env:JAVA_HOME)) {
    throw "Full JDK 17 or newer not found (java.exe and jlink.exe are required). Set JAVA_HOME."
}

$androidSdk = $env:ANDROID_HOME
if (-not $androidSdk) { $androidSdk = $env:ANDROID_SDK_ROOT }
if (-not $androidSdk) { $androidSdk = Join-Path $env:LOCALAPPDATA "Android\Sdk" }
if (-not (Test-Path -LiteralPath $androidSdk)) {
    throw "Android SDK not found. Set ANDROID_HOME or install it at $androidSdk"
}

$androidNdk = $env:ANDROID_NDK_HOME
if (-not $androidNdk) {
    $ndkRoot = Join-Path $androidSdk "ndk"
    $androidNdk = Get-ChildItem -LiteralPath $ndkRoot -Directory -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending |
        Select-Object -First 1 -ExpandProperty FullName
}
if (-not $androidNdk -or -not (Test-Path -LiteralPath $androidNdk)) {
    throw "Android NDK not found. Set ANDROID_NDK_HOME."
}

$env:ANDROID_HOME = $androidSdk
$env:ANDROID_SDK_ROOT = $androidSdk
$env:ANDROID_NDK_HOME = $androidNdk

if (-not (Get-Command cargo-ndk -ErrorAction SilentlyContinue)) {
    throw "cargo-ndk is missing. Install it with: cargo install cargo-ndk"
}

$rustTarget = if ($Abi -eq "arm64-v8a") { "aarch64-linux-android" } else { "x86_64-linux-android" }
rustup target add $rustTarget

$cargoArgs = @(
    "ndk", "-t", $Abi, "--platform", "26", "-o", $jniRoot,
    "build", "-p", "bible_android"
)
if ($Profile -eq "release") {
    $cargoArgs += "--release"
} else {
    $cargoArgs += @("--profile", "android-dev")
}
if ($EInk) {
    $cargoArgs += @("--features", "eink")
}

Push-Location $projectRoot
try {
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) { throw "Rust Android build failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

Get-ChildItem -LiteralPath $jniRoot -Recurse -Filter "libgpui_mobile*.so" -ErrorAction SilentlyContinue |
    Remove-Item -Force

$sdkProperty = ($androidSdk -replace '\\', '/').Replace(":", "\:")
[System.IO.File]::WriteAllText((Join-Path $androidRoot "local.properties"), "sdk.dir=$sdkProperty`n")

$gradleTask = if ($Profile -eq "release") { ":app:assembleRelease" } else { ":app:assembleDebug" }
Push-Location $androidRoot
try {
    & .\gradlew.bat --no-daemon "-PbibleAbi=$Abi" $gradleTask
    if ($LASTEXITCODE -ne 0) { throw "Gradle build failed with exit code $LASTEXITCODE" }
} finally {
    Pop-Location
}

$sourceApk = Join-Path $androidRoot "app\build\outputs\apk\$Profile\app-$Profile.apk"
if ($Profile -eq "release") {
    $unsigned = Join-Path $androidRoot "app\build\outputs\apk\release\app-release-unsigned.apk"
    $keyDir = Join-Path $HOME ".android\MyOwnBible"
    $keyFile = Join-Path $keyDir "release.p12"
    $signer = Get-ChildItem "$androidSdk\build-tools\*\apksigner.bat" |
        Sort-Object { [version]($_.Directory.Name -split '-')[0] } -Descending |
        Select-Object -First 1 -ExpandProperty FullName
    if (!$signer) { throw "Android SDK apksigner is required" }
    $password = Get-Content (Join-Path $keyDir "release.dpapi") | ConvertTo-SecureString
    try {
        $env:MYOWNBIBLE_SIGN_PASS = [Net.NetworkCredential]::new("", $password).Password
        & $signer sign --ks $keyFile --ks-key-alias myownbible --ks-pass env:MYOWNBIBLE_SIGN_PASS --out $sourceApk $unsigned
        if ($LASTEXITCODE -ne 0) { throw "Release signing failed" }
    } finally {
        $env:MYOWNBIBLE_SIGN_PASS = $null
        $password.Dispose()
    }
    & $signer verify --print-certs $sourceApk
    if ($LASTEXITCODE -ne 0) { throw "Release signature verification failed" }
}
if (-not (Test-Path -LiteralPath $sourceApk)) { throw "APK not found at $sourceApk" }
$dist = Join-Path $projectRoot "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$variant = if ($EInk) { "E-ink-" } else { "" }
$targetApk = Join-Path $dist "MyOwnBible-$variant$Profile-$Abi.apk"
Copy-Item -LiteralPath $sourceApk -Destination $targetApk -Force
Write-Host "APK: $targetApk"

if ($Install) {
    $adb = Join-Path $androidSdk "platform-tools\adb.exe"
    if (-not (Test-Path -LiteralPath $adb)) { throw "adb not found at $adb" }
    & $adb install -r $targetApk
    if ($LASTEXITCODE -ne 0) { throw "adb install failed with exit code $LASTEXITCODE" }
}

