# Builds the release exe, the NSIS setup and the portable zip into app\target\installer.
# Needs NSIS and a stable Visual Studio (or Build Tools) with the C++ workload.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$app = Join-Path $root 'app'
$out = Join-Path $app 'target\installer'
$programFilesX86 = ${env:ProgramFiles(x86)}

$makensis = @(
    (Get-Command makensis -ErrorAction SilentlyContinue).Source
    "$programFilesX86\NSIS\makensis.exe"
    Get-ChildItem "$env:LOCALAPPDATA\tauri\NSIS*\makensis.exe" -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | ForEach-Object FullName
) | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -First 1
if (-not $makensis) { throw 'makensis.exe not found. Install NSIS 3 (https://nsis.sourceforge.io).' }

# No -prerelease: preview runtimes must not be shipped.
$vswhere = "$programFilesX86\Microsoft Visual Studio\Installer\vswhere.exe"
if (-not (Test-Path -LiteralPath $vswhere)) { throw 'vswhere.exe not found. Install Visual Studio Build Tools (C++).' }
$vsPaths = & $vswhere -products '*' -property installationPath
if ($LASTEXITCODE -ne 0) { throw "vswhere failed ($LASTEXITCODE)" }
$msvcp = $vsPaths |
    ForEach-Object { Get-ChildItem "$_\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT\msvcp140.dll" -ErrorAction SilentlyContinue } |
    Sort-Object { $_.VersionInfo.FileVersionRaw } -Descending | Select-Object -First 1
# Older runtimes crash the Hub at startup (std::mutex layout change in 14.40).
if (-not $msvcp -or $msvcp.VersionInfo.FileVersionRaw -lt [version]'14.40') {
    throw 'No Visual C++ x64 redistributable DLLs >= 14.40 found in a stable Visual Studio.'
}
$crtDir = $msvcp.DirectoryName
$dlls = 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll' | ForEach-Object { Join-Path $crtDir $_ }
foreach ($dll in $dlls) {
    $status = (Get-AuthenticodeSignature -LiteralPath $dll).Status
    if ($status -ne 'Valid') { throw "Signature of $dll is $status" }
}

# cargo only reads app\.cargo\config.toml when it runs inside app\.
Push-Location $app
try {
    cargo build --release --locked --target-dir target
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
} finally {
    Pop-Location
}
$exe = Join-Path $app 'target\release\portable-software-hub.exe'
# build.rs writes the Cargo.toml version into the exe.
$version = (Get-Item -LiteralPath $exe).VersionInfo.FileVersionRaw.ToString(3)

if (Test-Path -LiteralPath $out) { Remove-Item -LiteralPath $out -Recurse -Force }
New-Item -ItemType Directory $out | Out-Null
$setup = Join-Path $out "portable-software-hub_${version}_x64-setup.exe"
$zip = Join-Path $out "portable-software-hub_${version}_x64-portable.zip"

& $makensis /V2 /WX /INPUTCHARSET UTF8 "/DVERSION=$version" "/DEXE_PATH=$exe" "/DCRT_DIR=$crtDir" `
    "/DICON=$app\icons\icon.ico" "/DOUT_FILE=$setup" (Join-Path $root 'installer\hub.nsi')
if ($LASTEXITCODE -ne 0) { throw "makensis failed ($LASTEXITCODE)" }
Compress-Archive -LiteralPath (@($exe) + $dlls) -DestinationPath $zip

foreach ($file in $setup, $zip) {
    $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
    Set-Content -LiteralPath "$file.sha256" "$hash  $(Split-Path $file -Leaf)`n" -NoNewline -Encoding ascii
}
Write-Host "Visual C++ runtime $($msvcp.VersionInfo.FileVersionRaw) from $crtDir"
Get-ChildItem -LiteralPath $out | ForEach-Object { Write-Host "$($_.Length)`t$($_.FullName)" }
