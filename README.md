![Rusty Invoke](docs/images/banner.svg)

# Rusty Invoke

Find commands in a Windows app’s **actual Win32 menu bar**. Invoke reads the window you choose with a hotkey. It does not index your desktop, guess commands from an app name or replay shortcuts.

[Download the latest Windows release](https://github.com/rusty-win-tools/Invoke/releases/latest) and run `Invoke.exe`. No administrator setup, background service or account is needed.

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

The shortcut uses Windows `RegisterHotKey`, not a keyboard hook. **Turn off** releases it and clears the current menu. Closing Invoke releases the shortcut; it does not install an autostart task. The chosen chord, enabled preference and Ready-only filter are stored in `%LOCALAPPDATA%\Invoke\shortcut`. The shell also stores appearance and a single-instance lock in this folder.

Only one menu snapshot is displayed, with a three-minute expiry. A new hotkey request replaces it. No app titles, commands, searches, screenshots or activity logs are saved or transmitted. No clipboard, file contents or user account access is required.

## Build and tests

Use stable Rust for Windows MSVC, Visual Studio C++ Build Tools and the Windows SDK (including `rc.exe`). The app uses `windows-sys` and the vendored `pulse_ui` eframe/egui shell.

```powershell
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
.\release.ps1
```

Choose `.\release.ps1 -Architecture x64` or `-Architecture arm64` with the matching Rust and MSVC components installed. Tests use an unattached Win32 menu, headless UI fixtures and an in-memory platform adapter. They do not register a real hotkey, inspect a desktop or send messages to real apps.
