<p align="center"><img src="docs/images/banner.svg" width="100%" alt="Rusty Invoke: Find commands in the active application"></p>
<h1 align="center"><img src="docs/images/icon.svg" width="40" height="40" align="middle" alt=""> Rusty Invoke</h1>
<p align="center">
  <a href="https://github.com/rusty-win-tools/Invoke/actions/workflows/windows.yml"><img src="https://github.com/rusty-win-tools/Invoke/actions/workflows/windows.yml/badge.svg?branch=main" alt="Windows CI and release"></a>
  <a href="https://github.com/rusty-win-tools/Invoke/actions/workflows/security.yml"><img src="https://github.com/rusty-win-tools/Invoke/actions/workflows/security.yml/badge.svg?branch=main" alt="Repository security"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
</p>
<p align="center"><a href="#windows-downloads">Install</a> &middot; <a href="#search-a-menu">Search a menu</a> &middot; <a href="#lifecycle-and-privacy">Privacy</a> &middot; <a href="#build-and-tests">Build</a> &middot; <a href="https://github.com/rusty-win-tools/Invoke/blob/main/docs/images/icon.ico?raw=true">Windows icon</a></p>

Find commands in a Windows app’s **actual Win32 menu bar**. Invoke reads the window you choose with a hotkey. It does not index your desktop, guess commands from an app name or replay shortcuts.

## Windows downloads

Choose the download that matches **Settings > System > About > System type**. No GitHub account is required.

| Your PC | Installer | Portable |
| --- | --- | --- |
| Intel or AMD (x64) | [Install x64](https://github.com/rusty-win-tools/Invoke/releases/latest/download/Invoke-windows-x64.msi) | [x64 ZIP](https://github.com/rusty-win-tools/Invoke/releases/latest/download/Invoke-windows-x64.zip) |
| Windows on Arm (ARM64) | [Install ARM64](https://github.com/rusty-win-tools/Invoke/releases/latest/download/Invoke-windows-arm64.msi) | [ARM64 ZIP](https://github.com/rusty-win-tools/Invoke/releases/latest/download/Invoke-windows-arm64.zip) |

- **Installer:** Close the app before updating. Run the MSI, then open **Rusty Invoke** from Start. It installs for your account only. Uninstall in **Settings > Apps** without removing your data or portable copies.
- **Portable:** Extract the **entire ZIP** into a new folder and run `Invoke.exe`. Keep `rusty-invoke-engine.exe`, the runtime, resources and subfolders together.

Both formats contain the WinUI 3 app, its local Rust engine, .NET and the Windows App SDK.
`Invoke.exe` alone is not a portable copy. To check the download in PowerShell, run
`Get-FileHash .\Invoke-windows-x64.msi -Algorithm SHA256`, replacing the filename with your MSI or ZIP.
Compare the hash with the entry in [SHA256SUMS.txt](https://github.com/rusty-win-tools/Invoke/releases/latest/download/SHA256SUMS.txt) from the same release.

No administrator setup, background service or account is needed.

## Search a menu

1. Enable **Ctrl+Alt+J**, or open **Shortcut** to choose a different Ctrl+Alt, Ctrl+Shift or Ctrl+Alt+Shift letter combination. The shortcut is initially off. If Windows reports a conflict, choose another combination. An unsuccessful replacement leaves the working shortcut in place.
2. Leave Invoke open or minimized. Focus another app’s main window and press the shortcut. Invoke captures that window before coming forward and reads its attached menus on a worker thread.
3. Type a command, part of a path such as `view > zoom`, or an accelerator such as `Ctrl+F`. Terms can match different parts of the path. **Ready only** filters out commands that cannot run. A check mark means the app reported a checked item.
4. Click a row or use **↑ / ↓** and **Page Up / Page Down** while searching. Review its path, shortcut and availability. **Enter** in search or the **Invoke** button requests the selected Ready command and switches to the app. Selecting a row alone does not run anything.

**Ctrl+F** focuses search. **F5** refreshes this window’s snapshot. **Esc** clears a search first, then returns to the app without running anything. **Clear** forgets the snapshot without switching windows. **Ctrl+B** toggles the sidebar.

## Support and safety

Invoke uses `GetMenu` and `GetMenuItemInfoW` for attached, text-based Win32 menus, not UI Automation or screen reading. Shortcuts are shown only when supplied in the menu caption. Web views, modern custom menus, ribbons, toolbars and owner-drawn or lazily populated menus may expose no usable commands. Try the app’s main window after it finishes loading. Invoke does not open menus to populate them.

Only exact, supported English menu paths for ordinary Find, Go To, Select All, Zoom, Word Wrap and selected view toggles are eligible. Unrecognized or localized labels are browse-only. Disabled items and parents, nonstandard dispatch styles, duplicate paths or IDs, reserved IDs and unexpected accelerator labels cannot run. System menus are not read. Protected or elevated windows, standard dialogs and recognized shell, system and sensitive apps are excluded. Some private-looking labels and recent-item lists are omitted; filtering is not a guarantee that app-provided labels contain no personal information.

Invoke checks the window, process identity, menu path, ID and state again before and after switching focus. A changed or ambiguous command is refused. A supported request sends one bounded Win32 `WM_COMMAND`, not simulated mouse or keyboard input. The app controls its labels and what its IDs do, so use only trusted apps. A timeout does not prove the command failed: check the app before trying again. Invoke never retries automatically.

## Lifecycle and privacy

The shortcut uses Windows `RegisterHotKey`, not a keyboard hook. **Turn off** releases it and clears the current menu. Closing Invoke releases the shortcut; it does not install an autostart task. The chosen chord, enabled preference and Ready-only filter are stored in `%LOCALAPPDATA%\Rusty\Invoke.WinUI\shortcut`. The shell also stores appearance and a single-instance lock in this folder.

Only one menu snapshot is displayed, with a three-minute expiry. A new hotkey request replaces it. No app titles, commands, searches, screenshots or activity logs are saved or transmitted. No clipboard, file contents or user account access is required.

## App updates

**App updates > Check for updates** compares this copy with the latest stable release on GitHub.
Turn on **Check automatically** for daily checks while the app is open and an in-app notice for each new version.
Checks are optional and off by default. They request only this app's public release address, never upload
your files or install anything. Check preferences and results are saved locally.

## Worksets and offline guide

Open **Worksets** from the sidebar or press **Ctrl+Alt+J**. Search page names,
saved worksets and the built-in guide. Press Enter to open the first matching page.
Choose **Build**, add pages in the order you use them, rearrange the steps and
save a named workset. Reopen it under **Saved** and choose a step to go there.
Press **Ctrl+Alt+J** again to pick up at the next step. A step changes the view;
it never automatically runs a command. Up to 24 worksets are stored locally in
`worksets.txt` alongside appearance settings.

## WinUI 3 and local builds

The Windows downloads use WinUI 3 and a local Rust engine. Settings and
Worksets live in `%LOCALAPPDATA%\Rusty\Invoke.WinUI`, separate from the classic app.

For a framework-dependent build, use the .NET 10 SDK, Windows App Runtime 2, stable Rust
for MSVC, Visual C++ tools and the Windows SDK:

```powershell
dotnet build .\winui\RustyInvoke.csproj -c Release -r win-x64 -p:Platform=x64
cargo test --locked --release --manifest-path .\winui\engine\Cargo.toml
```

Open `Invoke.exe` in the build output. Keep `rusty-invoke-engine.exe` and
the other output files beside it. Press **Ctrl+Alt+J** for Worksets and help.

For a self-contained build, run `.\release.ps1` from the repository root.
It checks the Rust engine, publishes the WinUI project and verifies the ZIP
under `dist`. The root Cargo project also contains the classic interface.
GitHub Actions builds x64 and ARM64, checks the installers against the ZIPs,
and publishes both formats and checksums only for the PR merge at the tip of `main`.

## Build and tests

Use stable Rust for Windows MSVC, Visual Studio C++ Build Tools and the Windows SDK (including `rc.exe`). The classic app uses `windows-sys` and the vendored `pulse_ui` eframe/egui shell.

```powershell
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
.\release.ps1
```

Choose `.\release.ps1 -Architecture x64` or `-Architecture arm64` with the matching Rust and MSVC components installed. Tests use an unattached Win32 menu, headless UI fixtures and an in-memory platform adapter. They do not register a real hotkey, inspect a desktop or send messages to real apps.

### Build the Windows installer

From the repository root in PowerShell 7.3 or later, with the .NET 10 SDK:

```powershell
.\release.ps1 -Architecture x64
.\installer\build.ps1 -Architecture x64
```

Use `arm64` in both commands for Windows on Arm. The installer script restores WiX 5.0.2
in a temporary folder and checks every installed file against the ZIP before writing
the MSI to `dist`.
