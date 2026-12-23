# Plan for Hub 0.1.4: moved apps without the old link

Goal: after moving the Apps folder nothing is left at the old place. Apps already moved by 0.1.3 are cleaned up the same way.
Start condition: 0.1.3 released, and at least one real move done on the owner's machines without trouble.

1. Find affected apps: scan HKCU Uninstall for paths under the old Apps root (not only catalog products). Compare without quotes, ignoring case, on a folder boundary. Refuse if an HKLM entry, a Run value or an `HKCU\Software\Classes` command points there and is not handled.
2. Rewrite, keeping quotes: DisplayIcon, UninstallString, QuietUninstallString, InstallLocation, and the default value of `HKCU\Software\<Publisher>\<DisplayName>`, which Tauri installers read on upgrade.
3. Shortcuts: Start Menu (with subfolders), Desktop, taskbar pins. Load and save with IShellLink (target, working folder, icon), so the AppUserModelID stays.
4. Safety: old registry values and copies of the shortcuts go into the existing move journal first. The junction is removed last, after a check that every app's exe and uninstaller exist at the new path. Any failure restores the old values and keeps the junction.
5. Existing junctions from 0.1.3: Settings offers "Dọn liên kết cũ", which runs steps 1-4. Unknown apps found under Apps: keep the junction and name them.
6. Tests: registry work against a temporary HKCU key as the installer tests do; real shortcuts in a temp folder; a CI run that installs a real Sổ Cái, moves it, updates it and uninstalls it.
7. Release: normal flow, with the owner's OK.
