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
$slugRe = '^[a-z0-9]+(-[a-z0-9]+){1,15}$'

if ($Type -eq 'release') {
    if ($Slug -notmatch '^v\d+\.\d+\.\d+$') {
        throw "release slug must be v<major>.<minor>.<patch>, got: $Slug"
    }
    $base = 'dev'
} elseif ($Type -eq 'hotfix') {
    if ($Slug -notmatch $slugRe) {
        throw "slug must use a-z0-9 and '-' only (3-64 chars), got: $Slug"
    }
    $base = 'main'
} else {
    if ($Slug -notmatch $slugRe) {
        throw "slug must use a-z0-9 and '-' only (3-64 chars), got: $Slug"
    }
    $base = 'dev'
}

$branch = "$Type/$Slug"

git fetch origin --prune
git switch $base
git pull --ff-only origin $base
if (git show-ref --verify --quiet "refs/heads/$branch") {
    throw "Branch $branch already exists locally."
}
git switch -c $branch
Write-Host "Created $branch from $base"
Write-Host "Next: commit with Conventional Commits, then 'git push -u origin $branch'"
