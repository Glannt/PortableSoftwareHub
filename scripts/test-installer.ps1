# Smoke test for the setup built by build-installer.ps1. Installs into a temp folder, but the
# Uninstall key and the shortcuts belong to the current user, so it refuses to run over a real install.
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$name = 'Portable Software Hub'
$exeName = 'portable-software-hub.exe'
$dllNames = 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\PortableSoftwareHub'
$startLink = Join-Path ([Environment]::GetFolderPath('Programs')) "$name.lnk"
$desktopLink = Join-Path ([Environment]::GetFolderPath('Desktop')) "$name.lnk"
$realDir = Join-Path $env:LOCALAPPDATA 'Programs\PortableSoftwareHub'
$dataDirs = (Join-Path $env:APPDATA 'PortableSoftwareHub'), (Join-Path $env:USERPROFILE 'PortableHub')
$builtExe = Join-Path $root "app\target\release\$exeName"
# The space in the name is deliberate: a user name may contain one.
$dir = Join-Path $env:LOCALAPPDATA "Temp\hub installer test $([guid]::NewGuid().ToString('N'))"
$installed = Join-Path $dir $exeName

function Assert($ok, $what) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok   $what"
}

function Get-Sha($path) { (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash }

function Invoke-Setup($arguments = "/S /D=$dir") {
    (Start-Process $setup -ArgumentList $arguments -Wait -PassThru).ExitCode
}

# With _?= the uninstaller runs in place, so its exit code is the real one (it cannot delete itself then).
function Invoke-UninstallInPlace {
    (Start-Process (Join-Path $dir 'uninstall.exe') -ArgumentList "/S _?=$dir" -Wait -PassThru).ExitCode
}

# Antivirus holds freshly written files for a moment. That must not look like a running Hub.
function Invoke-WhileFilesAreScanned($file, $arguments, $links = @()) {
    $locks = $exeName, 'msvcp140.dll' | ForEach-Object { [IO.File]::Open((Join-Path $dir $_), 'Open', 'Read', 'Read') }
    $linkLocks = $links | ForEach-Object { [IO.File]::Open($_, 'Open', 'Read', 'Read') }
    try {
        $process = Start-Process $file -ArgumentList $arguments -PassThru
        $null = $process.Handle # Windows PowerShell loses ExitCode without this.
        Start-Sleep -Seconds 2
    } finally {
        $locks | ForEach-Object { $_.Dispose() }
        # Held longer: the uninstaller only reaches the shortcuts once the program files are free.
        if ($linkLocks) { Start-Sleep -Seconds 2 }
        $linkLocks | ForEach-Object { $_.Dispose() }
    }
    $process.WaitForExit()
    $process.ExitCode
}

# Not Start-Process -Wait: that also waits for the Hub which the setup starts.
function Start-RelaunchSetup {
    $process = Start-Process $setup -ArgumentList "/S /RELAUNCH /D=$dir" -PassThru
    $null = $process.Handle # Windows PowerShell loses ExitCode without this.
    $process
}

# Compares by path, so a Hub installed or running elsewhere is never touched.
function Get-InstalledHub { Get-Process -Name portable-software-hub -ErrorAction SilentlyContinue | Where-Object Path -eq $installed }

function Wait-RelaunchedHub {
    $deadline = (Get-Date).AddSeconds(15)
    do {
        $hub = @(Get-InstalledHub)
        if ($hub) { return $hub.Count }
        Start-Sleep -Milliseconds 50
    } while ((Get-Date) -lt $deadline)
    0
}

function Stop-InstalledHub { Get-InstalledHub | ForEach-Object { $_.Kill(); $_.WaitForExit() } }

function Get-LinkTarget($path) { (New-Object -ComObject WScript.Shell).CreateShortcut($path).TargetPath }

function Get-InstallState {
    $files = Get-ChildItem -LiteralPath $dir -Recurse -File | ForEach-Object { "$($_.FullName)|$(Get-Sha $_.FullName)" }
    $values = (Get-ItemProperty $key).PSObject.Properties | Where-Object Name -NotLike 'PS*' | ForEach-Object { "$($_.Name)=$($_.Value)" }
    $links = $startLink, $desktopLink | ForEach-Object { "$_|$(Get-Sha $_)" }
    ($files + $values + $links) -join "`n"
}

# Names, sizes and times only: PortableHub\release-keys holds private keys, never read them.
function Get-DataState {
    (Get-ChildItem -LiteralPath $dataDirs -Recurse -File -Force |
        ForEach-Object { "$($_.FullName)|$($_.Length)|$($_.LastWriteTimeUtc.Ticks)" }) -join "`n"
}

function Assert-Installed($step, $desktop) {
    Assert ((Get-Sha $installed) -eq (Get-Sha $builtExe)) "$step`: installed exe is the built exe"
    foreach ($dll in $dllNames) {
        Assert ((Get-Item -LiteralPath (Join-Path $dir $dll)).VersionInfo.FileVersionRaw -ge [version]'14.40') "$step`: $dll >= 14.40"
    }
    $entry = Get-ItemProperty $key
    Assert ($entry.DisplayName -eq $name -and $entry.Publisher -eq $name) "$step`: name and publisher"
    Assert ($entry.DisplayVersion -eq $version) "$step`: DisplayVersion is $version (Cargo.toml)"
    Assert ($entry.InstallLocation -eq $dir) "$step`: InstallLocation"
    Assert ($entry.DisplayIcon -eq "`"$installed`",0") "$step`: DisplayIcon"
    Assert ($entry.UninstallString -eq "`"$dir\uninstall.exe`"") "$step`: UninstallString"
    Assert ($entry.QuietUninstallString -eq "`"$dir\uninstall.exe`" /S") "$step`: QuietUninstallString"
    Assert ((Get-LinkTarget $startLink) -eq $installed) "$step`: Start Menu shortcut"
    Assert ((Test-Path -LiteralPath $desktopLink) -eq $desktop) "$step`: Desktop shortcut present = $desktop"
    if ($desktop) { Assert ((Get-LinkTarget $desktopLink) -eq $installed) "$step`: Desktop shortcut target" }
    Assert (-not (Get-InstalledHub)) "$step`: Hub not launched"
}

foreach ($path in $key, $startLink, $desktopLink, $realDir) {
    if (Test-Path -LiteralPath $path) { throw "A Hub install already exists ($path). Refusing to test on this account." }
}

$setups = @(Get-ChildItem (Join-Path $root 'app\target\installer\*-setup.exe') -ErrorAction SilentlyContinue)
if ($setups.Count -ne 1) { throw "Expected one setup in app\target\installer, found $($setups.Count). Run scripts\build-installer.ps1 first." }
$setup = $setups[0].FullName

$metadata = cargo metadata --no-deps --locked --format-version 1 --manifest-path (Join-Path $root 'app\Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed ($LASTEXITCODE)" }
$version = ($metadata | ConvertFrom-Json).packages[0].version

$running = $null
$seededDirs = @()
try {
    # On a clean machine (CI) seed dummy data, so that "untouched" is not checked against nothing.
    foreach ($data in $dataDirs) {
        if (-not (Test-Path -LiteralPath $data)) {
            New-Item -ItemType Directory $data | Out-Null
            $seededDirs += $data
            Set-Content -LiteralPath (Join-Path $data 'installer-test.txt') 'dummy'
        }
    }
    $dataBefore = Get-DataState

    Assert ((Invoke-Setup) -eq 0) 'install: exit code 0'
    Assert-Installed 'install' $true

    # ping stands in for the Hub: a real Hub would write to the user's data folders.
    Copy-Item -LiteralPath (Join-Path $env:SystemRoot 'System32\ping.exe') $installed -Force
    $running = Start-Process $installed -ArgumentList '-t 127.0.0.1' -WindowStyle Hidden -PassThru
    Start-Sleep -Seconds 1
    Assert (-not $running.HasExited) 'running: stand-in process is alive'
    $before = Get-InstallState
    Assert ((Invoke-Setup) -eq 2) 'running: setup exits 2'
    Assert ((Invoke-UninstallInPlace) -eq 2) 'running: uninstall exits 2'
    Assert (-not $running.HasExited) 'running: process still alive'
    Assert ((Get-InstallState) -eq $before) 'running: files, registry and shortcuts unchanged'
    $running.Kill()
    $running.WaitForExit()
    $running = $null

    Assert ((Invoke-Setup) -eq 0) 'upgrade: exit code 0'
    Assert-Installed 'upgrade' $true

    Assert ((Invoke-Setup '/S') -eq 0) 'upgrade without /D: exit code 0'
    Assert-Installed 'upgrade without /D' $true
    Assert (-not (Test-Path -LiteralPath $realDir)) 'upgrade without /D: default folder not used'

    Remove-Item -LiteralPath $desktopLink
    Assert ((Invoke-WhileFilesAreScanned $setup "/S /D=$dir") -eq 0) 'reinstall over briefly locked files: exit code 0'
    Assert-Installed 'reinstall' $false

    $foreign = Join-Path $dir 'foreign.txt'
    Set-Content -LiteralPath $foreign 'not ours'
    Start-Process (Join-Path $dir 'uninstall.exe') -ArgumentList '/S' -Wait
    $deadline = (Get-Date).AddSeconds(60)
    while ((Test-Path $key) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
    Assert (-not (Test-Path $key)) 'uninstall: Apps entry gone'
    Assert (-not (Test-Path -LiteralPath $startLink)) 'uninstall: Start Menu shortcut gone'
    Assert ((Get-ChildItem -LiteralPath $dir -Force).Name -join ',' -eq 'foreign.txt') 'uninstall: only the foreign file is left'

    Assert ((Invoke-Setup) -eq 0) 'second install: exit code 0'
    Assert-Installed 'second install' $true
    Assert ((Invoke-WhileFilesAreScanned (Join-Path $dir 'uninstall.exe') "/S _?=$dir" @($startLink, $desktopLink)) -eq 0) 'second uninstall over briefly locked files: exit code 0'
    Assert ((Get-ChildItem -LiteralPath $dir -Force).Name -join ',' -eq 'foreign.txt,uninstall.exe') 'second uninstall: program files gone'
    Assert (-not (Test-Path $key)) 'second uninstall: Apps entry gone'
    Assert (-not ((Test-Path -LiteralPath $startLink) -or (Test-Path -LiteralPath $desktopLink))) 'second uninstall: shortcuts gone'

    # An entry whose folder is gone or not recorded must not decide where the Hub goes.
    foreach ($stale in (Join-Path $dir 'missing'), '') {
        New-Item $key -Force | Out-Null
        Set-ItemProperty $key InstallLocation $stale
        Assert ((Invoke-Setup '/S') -eq 0) "stale InstallLocation '$stale': exit code 0"
        Assert ((Get-ItemProperty $key).InstallLocation -eq $realDir) 'stale InstallLocation: entry points to the default folder'
        Assert ((Get-Sha (Join-Path $realDir $exeName)) -eq (Get-Sha $builtExe)) 'stale InstallLocation: exe is in the default folder'
        Assert (-not (Test-Path -LiteralPath (Join-Path $dir 'missing'))) 'stale InstallLocation: old folder not recreated'
        Assert ((Start-Process (Join-Path $realDir 'uninstall.exe') -ArgumentList "/S _?=$realDir" -Wait -PassThru).ExitCode -eq 0) 'stale InstallLocation: uninstall exits 0'
        Remove-Item -LiteralPath $realDir -Recurse
    }

    Assert ((Get-DataState) -eq $dataBefore) 'data folders untouched'

    # The portable zip must hold exactly the same program files as the setup.
    $zip = Join-Path $root "app\target\installer\portable-software-hub_${version}_x64-portable.zip"
    $unzipped = Join-Path $dir 'zip'
    Expand-Archive -LiteralPath $zip -DestinationPath $unzipped
    $zipNames = (Get-ChildItem -LiteralPath $unzipped -Recurse -File).Name | Sort-Object
    Assert (($zipNames -join ',') -eq ((@($exeName) + $dllNames | Sort-Object) -join ',')) 'zip: exe and 3 DLLs only'
    Assert ((Get-Sha (Join-Path $unzipped $exeName)) -eq (Get-Sha $builtExe)) 'zip: exe is the built exe'

    foreach ($file in $setup, $zip) {
        Assert ((Get-Content "$file.sha256") -eq "$((Get-Sha $file).ToLowerInvariant())  $(Split-Path $file -Leaf)") "sha256 file of $(Split-Path $file -Leaf)"
    }
    # /RELAUNCH starts the real Hub, which writes to the data folders: only where both are ours (CI).
    if ($seededDirs.Count -ne $dataDirs.Count) {
        Write-Host 'skip /RELAUNCH: this account has real Hub data.'
    } else {
        Assert ((Invoke-Setup) -eq 0) 'relaunch: base install exits 0'

        Copy-Item -LiteralPath (Join-Path $env:SystemRoot 'System32\ping.exe') $installed -Force
        $running = Start-Process $installed -ArgumentList '-t 127.0.0.1' -WindowStyle Hidden -PassThru
        $before = Get-InstallState
        $watch = [Diagnostics.Stopwatch]::StartNew()
        $process = Start-RelaunchSetup
        $process.WaitForExit()
        Assert ($process.ExitCode -eq 2) 'relaunch, Hub stays open: setup exits 2'
        Assert ($watch.Elapsed.TotalSeconds -ge 55) "relaunch, Hub stays open: waited $([int]$watch.Elapsed.TotalSeconds) s"
        Assert ((Get-InstallState) -eq $before) 'relaunch, Hub stays open: nothing changed'
        Assert (@(Get-InstalledHub).Count -eq 1) 'relaunch, Hub stays open: no second Hub'

        $process = Start-RelaunchSetup
        Start-Sleep -Seconds 8
        Assert (-not $process.HasExited) 'relaunch: setup still waits after 8 s'
        $running.Kill()
        $running.WaitForExit()
        $running = $null
        $process.WaitForExit()
        Assert ($process.ExitCode -eq 0) 'relaunch: exit code 0 once the Hub is closed'
        Assert ((Get-Sha $installed) -eq (Get-Sha $builtExe)) 'relaunch: new exe installed'
        Assert ((Wait-RelaunchedHub) -eq 1) 'relaunch: Hub started again'
        Stop-InstalledHub

        # A locked DLL makes the setup fail after the exe is written.
        $lock = [IO.File]::Open((Join-Path $dir 'msvcp140.dll'), 'Open', 'Read', 'Read')
        try {
            $process = Start-RelaunchSetup
            $process.WaitForExit()
            Assert ($process.ExitCode -eq 2) 'relaunch, install fails: exit code 2'
            Assert ((Wait-RelaunchedHub) -eq 1) 'relaunch, install fails: Hub started again'
        } finally {
            Stop-InstalledHub
            $lock.Dispose()
        }
    }
    Write-Host 'Installer smoke test passed.'
} finally {
    if ($running -and -not $running.HasExited) { $running.Kill(); $running.WaitForExit() }
    Stop-InstalledHub
    # Everything below was absent when the test started, so it belongs to the test.
    foreach ($path in $key, $startLink, $desktopLink, $realDir, $dir) {
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Recurse -Force }
    }
    foreach ($data in $seededDirs) {
        # The test created this folder, so all of it is test data (dummy file, files of the relaunched Hub).
        if (Test-Path -LiteralPath $data) { Remove-Item -LiteralPath $data -Recurse -Force }
    }
}
