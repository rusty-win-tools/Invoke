use crate::settings::Chord;
use anyhow::{Context, Result, ensure};
use std::{
    ptr::null_mut,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::Instant,
};
use windows_sys::Win32::{
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey},
        WindowsAndMessaging::*,
    },
};

pub struct Trigger {
    pub handle: isize,
    pub at: Instant,
    pub serial: u64,
}

#[derive(Default)]
struct Input {
    serial: AtomicU64,
    latest: Mutex<Option<Trigger>>,
    stopped: AtomicBool,
}

pub struct Hotkey {
    pub chord: Chord,
    pub owner: isize,
    input: Arc<Input>,
    thread_id: u32,
    worker: Option<thread::JoinHandle<()>>,
}

impl Hotkey {
    pub fn register(chord: Chord, owner: isize) -> Result<Self> {
        ensure!(
            owner != 0 && unsafe { IsWindow(owner as _) } != 0,
            "The Invoke window is unavailable."
        );
        let (tx, rx) = mpsc::sync_channel(1);
        let input = Arc::new(Input::default());
        let messages = input.clone();
        let worker = thread::Builder::new()
            .name("Invoke shortcut".into())
            .spawn(move || unsafe {
                let mut msg = MSG::default();
                PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                if RegisterHotKey(
                    null_mut(),
                    1,
                    chord.modifiers | MOD_NOREPEAT,
                    chord.key.into(),
                ) == 0
                {
                    let _ = tx.send(Err(std::io::Error::last_os_error()));
                    return;
                }
                if tx.send(Ok(GetCurrentThreadId())).is_ok() {
                    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                        if messages.stopped.load(Ordering::Acquire) {
                            break;
                        }
                        if msg.message != WM_HOTKEY || msg.wParam != 1 {
                            continue;
                        }
                        // This is the only point at which an external target is chosen.
                        let handle = GetForegroundWindow() as isize;
                        if handle == owner || handle == 0 {
                            continue;
                        }
                        let serial = messages.serial.fetch_add(1, Ordering::SeqCst) + 1;
                        if let Ok(mut latest) = messages.latest.lock() {
                            *latest = Some(Trigger {
                                handle,
                                at: Instant::now(),
                                serial,
                            });
                        }
                        if IsIconic(owner as _) != 0 {
                            ShowWindowAsync(owner as _, SW_RESTORE);
                        }
                        SetForegroundWindow(owner as _);
                    }
                }
                UnregisterHotKey(null_mut(), 1);
            })?;
        let thread_id = rx
            .recv()?
            .with_context(|| format!("{} is unavailable. Try another shortcut.", chord.label()))?;
        Ok(Self {
            chord,
            owner,
            input,
            thread_id,
            worker: Some(worker),
        })
    }

    pub fn take(&self) -> Option<Trigger> {
        self.input.latest.lock().ok()?.take()
    }

    pub fn current(&self, serial: u64) -> bool {
        self.input.serial.load(Ordering::SeqCst) == serial && self.running()
    }

    pub fn running(&self) -> bool {
        self.worker
            .as_ref()
            .is_some_and(|worker| !worker.is_finished())
    }
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        self.input.stopped.store(true, Ordering::Release);
        let sent = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) } != 0;
        if sent && let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
