use crate::{
    engine::{Platform, Window},
    menu::{Entry, Menu, Source, TOO_LARGE},
};
use std::{path::Path, ptr::null_mut, thread, time::Duration};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, HANDLE, HWND},
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    System::Threading::{
        GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    },
    UI::{Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::*},
};

pub struct Windows;

const UNREADABLE: &str =
    "The menu changed or Windows could not read it. Try again with the menu closed.";
const PROTECTED: &str =
    "System, protected and elevated windows are not supported. Choose a regular app window.";
const INVALID: &str =
    "The target window is no longer available. Focus its main window and try again.";

struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn restricted(app: &str, class: &str) -> bool {
    matches!(
        class,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "ConsoleWindowClass"
            | "#32768"
            | "#32769"
            | "#32770"
    ) || matches!(
        app.to_ascii_lowercase().as_str(),
        "explorer.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "taskmgr.exe"
            | "systemsettings.exe"
            | "mmc.exe"
            | "control.exe"
            | "regedit.exe"
            | "rundll32.exe"
            | "msiexec.exe"
            | "cmd.exe"
            | "pwsh.exe"
            | "powershell.exe"
            | "conhost.exe"
            | "windowsterminal.exe"
            | "consent.exe"
            | "logonui.exe"
            | "credentialuibroker.exe"
            | "securityhealthsystray.exe"
            | "sechealthui.exe"
            | "keepass.exe"
            | "keepassxc.exe"
            | "bitwarden.exe"
            | "1password.exe"
    )
}

fn process(pid: u32) -> Result<(String, u64), String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return Err(PROTECTED.into());
        }
        let handle = Owned(handle);
        let mut token = null_mut();
        if OpenProcessToken(handle.0, TOKEN_QUERY, &mut token) == 0 {
            return Err(PROTECTED.into());
        }
        let token = Owned(token);
        let mut elevation = TOKEN_ELEVATION::default();
        let mut size = 0;
        if GetTokenInformation(
            token.0,
            TokenElevation,
            (&raw mut elevation).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        ) == 0
            || elevation.TokenIsElevated != 0
        {
            return Err(PROTECTED.into());
        }
        let mut path = [0u16; 2048];
        let mut length = path.len() as u32;
        if QueryFullProcessImageNameW(handle.0, 0, path.as_mut_ptr(), &mut length) == 0 {
            return Err(PROTECTED.into());
        }
        let path = String::from_utf16(&path[..length as usize]).map_err(|_| PROTECTED)?;
        let app = Path::new(&path)
            .file_name()
            .and_then(|p| p.to_str())
            .ok_or(PROTECTED)?
            .to_owned();
        let mut start = FILETIME::default();
        let mut end = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetProcessTimes(handle.0, &mut start, &mut end, &mut kernel, &mut user) == 0 {
            return Err(INVALID.into());
        }
        let created = (u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime);
        Ok((app, created))
    }
}

impl Source for Windows {
    fn read(&self, menu: isize, remaining: usize) -> Result<Menu, String> {
        unsafe {
            let handle = menu as HMENU;
            let count = GetMenuItemCount(handle);
            let mut info = MENUINFO {
                cbSize: size_of::<MENUINFO>() as u32,
                fMask: MIM_STYLE,
                ..Default::default()
            };
            if count < 0 || GetMenuInfo(handle, &mut info) == 0 {
                return Err(UNREADABLE.into());
            }
            if count as usize > remaining {
                return Err(TOO_LARGE.into());
            }
            let mut entries = Vec::with_capacity(count as usize);
            for i in 0..count {
                let mut text = [0u16; 512];
                let mut item = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_ID | MIIM_FTYPE | MIIM_STATE | MIIM_STRING | MIIM_SUBMENU,
                    dwTypeData: text.as_mut_ptr(),
                    cch: text.len() as u32,
                    ..Default::default()
                };
                if GetMenuItemInfoW(handle, i as u32, 1, &mut item) == 0 {
                    return Err(UNREADABLE.into());
                }
                let len = item.cch as usize;
                let caption = if len > 0
                    && len < text.len() - 1
                    && item.fType & (MFT_SEPARATOR | MFT_OWNERDRAW | MFT_BITMAP) == 0
                {
                    String::from_utf16(&text[..len]).ok()
                } else {
                    None
                };
                entries.push(Entry {
                    id: item.wID,
                    caption,
                    submenu: (!item.hSubMenu.is_null()).then_some(item.hSubMenu as isize),
                    disabled: item.fState & MFS_DISABLED != 0,
                    checked: item.fState & MFS_CHECKED != 0,
                });
            }
            if GetMenuItemCount(handle) != count {
                return Err(UNREADABLE.into());
            }
            Ok(Menu {
                by_position: info.dwStyle & MNS_NOTIFYBYPOS != 0,
                entries,
            })
        }
    }
}

impl Platform for Windows {
    fn identify(&self, handle: isize) -> Result<Window, String> {
        unsafe {
            let hwnd = handle as HWND;
            let mut pid = 0;
            let tid = GetWindowThreadProcessId(hwnd, &mut pid);
            if tid == 0
                || pid == 0
                || IsWindowVisible(hwnd) == 0
                || IsIconic(hwnd) != 0
                || IsWindowEnabled(hwnd) == 0
                || GetAncestor(hwnd, GA_ROOT) != hwnd
            {
                return Err(INVALID.into());
            }
            if pid == std::process::id() || hwnd == GetShellWindow() || hwnd == GetDesktopWindow() {
                return Err(PROTECTED.into());
            }
            if IsHungAppWindow(hwnd) != 0 {
                return Err(
                    "This app is not responding. Wait for it to recover and try again.".into(),
                );
            }
            let mut class = [0u16; 256];
            let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
            if len <= 0 {
                return Err(INVALID.into());
            }
            let class = String::from_utf16_lossy(&class[..len as usize]);
            let (app, created) = process(pid)?;
            if restricted(&app, &class) {
                return Err(PROTECTED.into());
            }
            Ok(Window {
                handle,
                pid,
                tid,
                created,
                app,
                class,
                menu: GetMenu(hwnd) as isize,
            })
        }
    }

    fn foreground(&self) -> isize {
        unsafe { GetForegroundWindow() as isize }
    }

    fn focus(&self, handle: isize) -> Result<(), String> {
        if unsafe { SetForegroundWindow(handle as HWND) } != 0 {
            for _ in 0..15 {
                if self.foreground() == handle {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        Err("Windows did not switch to the target. No command sent.".into())
    }

    fn dispatch(&self, window: &Window, id: u32) -> Result<(), String> {
        unsafe {
            let hwnd = window.handle as HWND;
            let mut pid = 0;
            let mut gui = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if !(1..0xf000).contains(&id)
                || GetWindowThreadProcessId(hwnd, &mut pid) != window.tid
                || pid != window.pid
                || GetGUIThreadInfo(window.tid, &mut gui) == 0
                || gui.hwndActive != hwnd
                || gui.flags
                    & (GUI_INMENUMODE | GUI_INMOVESIZE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE)
                    != 0
                || !gui.hwndCapture.is_null()
                || IsWindowEnabled(hwnd) == 0
                || GetMenu(hwnd) as isize != window.menu
                || GetForegroundWindow() != hwnd
            {
                return Err("The window is no longer ready. No command sent.".into());
            }
            let flags = SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT;
            if SendMessageTimeoutW(hwnd, WM_COMMAND, id as usize, 0, flags, 800, null_mut()) == 0 {
                return Err("Windows blocked the request or the app did not reply. It may have acted; check before retrying.".into());
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{Status, scan};

    #[test]
    fn reads_an_unattached_win32_menu_fixture() {
        use windows_sys::w;
        let commands = unsafe {
            let bar = CreateMenu();
            let edit = CreatePopupMenu();
            assert!(!bar.is_null() && !edit.is_null());
            assert_ne!(AppendMenuW(bar, MF_POPUP, edit as usize, w!("&Edit")), 0);
            assert_ne!(AppendMenuW(edit, MF_STRING, 501, w!("&Find...\tCtrl+F")), 0);
            assert_ne!(AppendMenuW(edit, MF_SEPARATOR, 0, std::ptr::null()), 0);
            assert_ne!(
                AppendMenuW(edit, MF_GRAYED | MF_CHECKED, 502, w!("Select &All")),
                0
            );
            let result = scan(&Windows, bar as isize);
            DestroyMenu(bar);
            result.unwrap()
        };
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].path, "Edit  ›  Find...");
        assert_eq!(commands[0].shortcut, "Ctrl+F");
        assert_eq!(commands[0].status, Status::Ready);
        assert_eq!(commands[1].status, Status::Disabled);
        assert!(commands[1].checked);
    }

    #[test]
    fn refuses_system_windows_dialogs_and_known_sensitive_apps() {
        assert!(restricted("RegEdit.exe", "Editor"));
        assert!(restricted("ordinary.exe", "#32770"));
        assert!(restricted("KeePassXC.exe", "Document"));
        assert!(!restricted("fixture.exe", "Document"));
    }
}
