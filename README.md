# Reclaim

An open-source Windows companion for taking your disk back: uninstall apps and the junk they leave behind, see exactly what's filling a drive, clear caches, and strip out preinstalled bloat. It covers the jobs of Revo Uninstaller, WizTree, BleachBit, and the usual debloat scripts in one app.

> Status: early development. It works, but read what each action will do before confirming it.

## Download

Get the latest installer from [Releases](https://github.com/nalyDzzz/reclaim/releases/latest). Choose the `-setup.exe` if you're unsure; there's also an `.msi` and a portable `.exe` that runs without installing. Reclaim needs 64-bit Windows 10 or 11.

Builds aren't code-signed yet, so SmartScreen may show "Windows protected your PC". Select **More info**, then **Run anyway**.

Installed copies keep themselves up to date from 0.2.0 on: when a new version is out, an **Update** button appears in the title bar and installs it in place. The portable version links to the download instead.

## What it does

**Apps.** Lists everything in the Windows uninstall registry (machine-wide 64/32-bit and per-user), with real icons and sizes measured from each app's folder. Uninstalling runs the app's own uninstaller and waits for it, including uninstallers that hand off to a helper process. Then Reclaim scans for leftovers: install folders, AppData, ProgramData, Start menu and desktop shortcuts, registry settings keys, startup entries, and App Paths registrations. Each leftover is rated Certain, Likely, or Possible; only Certain ones are pre-selected. Tick several apps to uninstall them one after another, silently where the app supports it (Windows Installer apps, apps that register a silent uninstall, and NSIS uninstallers), then review everything they left behind in one list.

**Storage.** A parallel scan of any drive or folder builds a size tree you can drill into with a treemap, a sortable folder list, the largest files, and a breakdown by file type. Delete to the Recycle Bin or permanently. OneDrive online-only files count as zero, and junctions and symlinks aren't followed, so nothing is counted twice. To scan a folder straight from Explorer, right-click it (or a drive, or the empty space inside a folder) and choose **Scan with Reclaim**; on Windows 11 it's under **Show more options**.

**Cleanup.** Temp folders, Windows Update downloads, Delivery Optimization, error reports, crash dumps, browser caches (Chrome, Edge, Brave, Vivaldi, Opera, Firefox), app caches (Discord, Slack, VS Code, Cursor, Spotify, Steam), and developer caches (npm, pnpm, Yarn, Bun, pip/uv, Cargo, NuGet, Gradle, Maven, Go). It also clears the driver installers the NVIDIA app downloads. It warns when an app is open and holding its cache.

Bigger cleanups are listed separately and never chosen for you, since each one gives something up and says what before anything happens. Windows.old, the previous Windows that an upgrade keeps so you can go back, is removed by Windows' own cleanup handler, the same one Settings uses, and Reclaim says when the old accounts' folders in it still hold files. Windows Update cleanup removes the older component versions that updates replaced (what `DISM /StartComponentCleanup` does), with Windows' estimate of the space shown first. The hibernation file (hiberfil.sys) goes by turning hibernation off, which also turns off Fast Startup; the row says what that changes on this PC, like a laptop that hibernates on a low battery, and can turn hibernation back on. Reserved storage, the several gigabytes Windows holds back for updates, is turned off with DISM and can be turned back on the same way. Older restore points show how much space System Restore uses and go all at once, always keeping the newest, so the PC still has a way back. Temporary Windows installation files ($WINDOWS.~BT) go through Windows' own handler too. Unused Windows Installer files are the copies of app installers and updates in `C:\Windows\Installer` that no installed app or update uses, as Windows Installer and its registry both say; they go to the Recycle Bin, so one an app turns out to need can be put back.

**Startup.** Everything that starts with Windows in one list: the apps Task Manager shows, plus the scheduled tasks that run at sign-in or boot and the services your installed apps start automatically, which it doesn't. Apps use Task Manager's own switch, so the two always agree; tasks are disabled; services are set to start manually, so their app can still start them. Entries whose program is gone are flagged. Nothing is deleted.

**Debloat.** Remove preinstalled Store apps, Widgets and Copilot included, with the commonly removed ones flagged and notes on the ones some people need (Xbox, Phone Link…). Run as administrator, Reclaim also removes the copy Windows keeps for new accounts, so feature updates don't put the app back; apps you removed earlier that Windows still keeps a copy of are listed separately. Plus about 80 reversible switches, searchable, in groups:

- Privacy: telemetry, activity history, app launch tracking, location, Find My Device, feedback prompts, online speech recognition, inking and typing personalization, your language list for websites, search history and cloud results, background Store apps
- Ads and suggestions in Start, Settings, the lock screen, and the desktop (Spotlight), account notifications in Start, Bing and search highlights in search, and apps Windows or device makers install on their own
- Copilot and AI: Copilot, Recall, Click to Do, the AI service, and the AI in Notepad and Paint
- Microsoft Edge: ads and shopping, its prompts, Copilot and the sidebar, data collection, running in the background, and its desktop shortcut
- OneDrive: uninstall it (with a warning when it's backing up your folders), hide it in File Explorer, turn off its ads, or keep it from running
- Windows Update: driver updates, restarting while you're signed in, early feature updates, sharing updates with other PCs
- Start and the taskbar (news and interests and the Cortana button on Windows 10), File Explorer (This PC, Home, Gallery, recent files, frequent folders, Office.com files, duplicate USB drives, the classic right-click menu), snapping and Alt+Tab, dark mode, transparency, animations, and the shadows and other visual effects in Performance Options
- Gaming (mouse acceleration, the Sticky Keys prompt, Game Bar) and system settings (Fast Startup, notifications, automatic drive encryption, Storage Sense, long paths, blue screen details)
- Windows features: WSL, Windows Sandbox, Hyper-V, and .NET Framework 3.5

A switch that's only partly in place, say because you turned off part of it in Windows' own settings, says so. Reclaim remembers what you changed and checks on each start whether Windows turned ads, suggestions, tracking, or AI back on, with one click to redo it.

**Quick setup.** Presets (Essentials, Privacy, Gaming, No AI) list every change before they make any, and can make a System Restore point first. Save your setup to a file and load it on another PC to repeat it there, or give accounts made later on this PC the same settings.

## Safety model

- Leftover files go to the **Recycle Bin**, never straight to deletion.
- Registry keys and values are exported to a `.reg` backup before removal, under `%LOCALAPPDATA%\com.reclaim.desktop\registry-backups`.
- A protected-path list (`src-tauri/src/paths.rs`) blocks deletion of drive roots, Windows, Program Files itself, user profile folders, and other shared locations, no matter what the UI asks for. Registry removals have an equivalent guard (`is_protected_reg_key`).
- A folder is only treated as an app's own if its path contains a distinctive word from the app or publisher name. That keeps shared folders like Steam's icon cache from being picked up as leftovers.
- Commands that run uninstallers re-read the uninstall command from the registry instead of trusting the UI.
- Cleanup's bigger items that delete system files (Windows.old, Windows Update cleanup) are left to Windows' own Disk Cleanup handlers, loaded from System32 by name, so an elevated Reclaim never takes a COM class from a registration the user could change.
- Reclaim runs without admin rights by default. System-wide cleanup and HKLM leftovers ask you to restart it as administrator.

## Stack

- [Tauri 2](https://tauri.app) shell, with a ~2 MB installer that uses the WebView2 runtime already on Windows 10/11
- Rust backend: `winreg` for the registry, `windows` crate for Win32 (icons, ShellExecute, Recycle Bin, drives), `rayon` for parallel scans, `trash` for Recycle Bin moves
- React 19 + TypeScript + Tailwind CSS 4 frontend, `d3-hierarchy` for treemap layout
- Windows 11 Mica backdrop with a custom title bar

```
src/                    React UI
  features/apps/        installed apps, uninstall + leftover flow
  features/startup/     what starts with Windows
  features/storage/     drive picker, scan progress, treemap, lists
  features/cleanup/     junk and cache cleanup
  features/debloat/     Store apps and Windows tweaks
  lib/api.ts            typed wrappers for every Rust command
src-tauri/src/
  programs/             registry reader, icons, uninstaller, leftovers
  storage/              parallel scanner and in-memory size tree
  cleaner/              cleanup targets and deletion
  debloat/              AppX packages, the tweak catalog, Windows features, and checks for undone changes
  startup.rs            Run keys, Startup folders, logon tasks, auto-start services
  remembered.rs         what the user changed, so undone changes can be spotted
  paths.rs              known folders and the protected-path rules
  launch.rs             --scan from Explorer's menu, single-instance handoff
src-tauri/windows/      installer hooks that register the Explorer menu
```

## Development

Prerequisites: [Rust](https://rustup.rs) (MSVC toolchain; `rust-toolchain.toml` pins the version), Node 20+, pnpm, and the Visual Studio C++ Build Tools.

```powershell
pnpm install
pnpm tauri dev          # run the app with hot reload
pnpm tauri build        # build MSI and NSIS installers into src-tauri/target/release/bundle
cd src-tauri; cargo test   # backend tests
```

To test machine-wide cleanup and HKLM leftovers, use **Restart as administrator** in the sidebar; it relaunches the dev build elevated.

Every push and pull request runs formatting, Clippy, the type check, and the tests on Windows ([CI workflow](.github/workflows/ci.yml)).

### Releasing

1. Bump the version in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, and `package.json`, and commit.
2. Tag with release notes and push. The tag message body becomes the notes in the app's update dialog and at the top of the GitHub Release:
   ```powershell
   git tag -a v0.2.0 -m "Reclaim 0.2.0" -m "- Added the thing" -m "- Fixed the other thing"
   git push origin v0.2.0
   ```

The [release workflow](.github/workflows/release.yml) builds the installers, signs them for the in-app updater, and publishes them with `latest.json`, SHA-256 checksums, and generated notes. It refuses to run if the tag doesn't match the version in `tauri.conf.json`. To check the pipeline without publishing, run it by hand from `main` (`gh workflow run release.yml`); that builds and signs but releases nothing.

How it's locked down: the build runs third-party code with a read-only token and no secrets. The updater signing key lives in the `release` environment, which only `v*` tags and `main` can use, and only the signing job reads it. Only the final publish job can write to the repository, and every action is pinned to a commit.

## Roadmap

- Read the NTFS master file table directly when elevated, for WizTree-speed scans, exact on-disk sizes, and hard-link de-duplication
- Install tracing (snapshot before and after an install) for perfect leftover removal
- Duplicate file finder, and "stale" highlighting for files untouched in a year
- Browser extensions manager, startup apps manager, scheduled tasks review
- Restore points before risky operations, plus a history of everything removed
- Light theme

## License

Reclaim is free software under the [GNU General Public License v3.0 or later](LICENSE). You can use, study, change, and share it; versions you distribute must stay open under the same license.
