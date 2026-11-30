$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $root
git config core.hooksPath githooks
Write-Host "Git hooks enabled: githooks (core.hooksPath=githooks)"
