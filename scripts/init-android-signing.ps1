$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Windows DPAPI is required' }
$dir = Join-Path $HOME '.android\MyOwnBible'
New-Item -ItemType Directory -Path $dir -ErrorAction Stop | Out-Null
$key = Join-Path $dir 'release.p12'
$random = New-Object byte[] 32
$rng = [Security.Cryptography.RandomNumberGenerator]::Create()
try {
    $rng.GetBytes($random)
    $env:MYOWNBIBLE_SIGN_PASS = [Convert]::ToBase64String($random)
    ConvertTo-SecureString $env:MYOWNBIBLE_SIGN_PASS -AsPlainText -Force |
        ConvertFrom-SecureString | Set-Content (Join-Path $dir 'release.dpapi') -Encoding ascii
    & keytool -genkeypair -storetype PKCS12 -keystore $key -alias myownbible -keyalg RSA -keysize 4096 -validity 12000 -dname 'CN=MyOwnBible' -storepass:env MYOWNBIBLE_SIGN_PASS -noprompt
    if ($LASTEXITCODE -ne 0) { throw 'Release key generation failed' }
} finally {
    $env:MYOWNBIBLE_SIGN_PASS = $null
    $rng.Dispose()
    [Array]::Clear($random, 0, $random.Length)
}
