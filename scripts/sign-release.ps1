#Requires -Version 7.0
# Signs manifest.json for a Hub release, from the setup that CI built and tested.
# Usage: pwsh scripts/sign-release.ps1 -Setup <setup.exe> -ReleaseKey <key file> -Keytool <keytool.exe>
# Never reads or prints the key, never publishes: it only prints the command for the owner.
param(
    [Parameter(Mandatory)][string]$Setup,
    [Parameter(Mandatory)][string]$ReleaseKey,
    [Parameter(Mandatory)][string]$Keytool
)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
foreach ($file in $Setup, "$Setup.sha256", $ReleaseKey, $Keytool) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { throw "File not found: $file" }
}

$item = Get-Item -LiteralPath $Setup
$name = $item.Name
# The Hub accepts exactly this name for the version in the manifest.
if ($name -cnotmatch '^portable-software-hub_(\d+\.\d+\.\d+)_x64-setup\.exe$') { throw "Unexpected setup name: $name" }
$version = $Matches[1]
$built = "$($item.VersionInfo.ProductVersion)".Trim()
if ($built -ne $version) { throw "Setup is version '$built' but its name says $version" }
$hash = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
if ((Get-Content -LiteralPath "$($item.FullName).sha256" -Raw).Trim() -cne "$hash  $name") { throw "$name does not match its .sha256 file" }

$url = "https://github.com/Glannt/PortableSoftwareHub/releases/download/v$version/$name"
$json = & $Keytool sign-manifest --key $ReleaseKey --product portable-software-hub --version $version --channel stable --asset "$($item.FullName)=$url"
if ($LASTEXITCODE -ne 0) { throw "keytool sign-manifest failed ($LASTEXITCODE)" }
$manifest = Join-Path $item.DirectoryName 'manifest.json'
[IO.File]::WriteAllText($manifest, (($json -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))

$files = @(Get-ChildItem -LiteralPath $item.DirectoryName -File -Filter "portable-software-hub_${version}_x64-*" | ForEach-Object FullName) + $manifest
$quoted = ($files | ForEach-Object { '"{0}"' -f $_ }) -join ' '
Write-Host "Manifest: $manifest"
Write-Host 'Nothing is published yet. The owner runs:'
Write-Host "  gh release create v$version $quoted --repo Glannt/PortableSoftwareHub --title `"Portable Software Hub $version`" --notes-file <release notes>"
