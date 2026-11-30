param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('feature', 'fix', 'hotfix', 'release')]
    [string]$Type,

    [Parameter(Mandatory = $true)]
    [string]$Slug
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Set-Location $root

if ($Type -eq 'release') {
    if ($Slug -notmatch '^v\d+\.\d+\.\d+$') {
        throw "release slug phải có dạng v<major>.<minor>.<patch>, nhận: $Slug"
    }
    $base = 'dev'
} elseif ($Type -eq 'hotfix') {
    if ($Slug -notmatch '^[a-z0-9]+(-[a-z0-9]+){1,15}$') {
        throw "slug chỉ dùng a-z0-9 và '-' (3-64 ký tự), nhận: $Slug"
    }
    $base = 'main'
} else {
    if ($Slug -notmatch '^[a-z0-9]+(-[a-z0-9]+){1,15}$') {
        throw "slug chỉ dùng a-z0-9 và '-' (3-64 ký tự), nhận: $Slug"
    }
    $base = 'dev'
}

$branch = "$Type/$Slug"

git fetch origin --prune
git switch $base
git pull --ff-only origin $base
if (git show-ref --verify --quiet "refs/heads/$branch") {
    throw "Branch $branch đã tồn tại locally."
}
git switch -c $branch
Write-Host "Created $branch from $base"
Write-Host "Tiếp theo: commit (Conventional Commits) rồi 'git push -u origin $branch'"
