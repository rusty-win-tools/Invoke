use crate::{
    menu::{self, Command, Source, Status},
    win32::Windows,
};
use pulse_ui::{Latest, egui};
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Sender},
    },
    thread,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub handle: isize,
    pub pid: u32,
    pub tid: u32,
    pub created: u64,
    pub app: String,
    pub class: String,
    pub menu: isize,
}

pub struct Catalog {
    pub target: Window,
    pub commands: Vec<Command>,
}

pub trait Platform: Source {
    fn identify(&self, handle: isize) -> Result<Window, String>;
    fn foreground(&self) -> isize;
    fn focus(&self, handle: isize) -> Result<(), String>;
    fn dispatch(&self, window: &Window, id: u32) -> Result<(), String>;
}

pub enum Request {
    Inspect(isize),
    Refresh(Window),
    Return(Window),
    Invoke(Window, Command),
}

pub enum Reply {
    Catalog(Catalog),
    Returned,
    Sent,
}

type ResultMessage = Result<Reply, String>;

const CHANGED: &str = "The target or its menu changed. Focus the app and press the shortcut again.";
const CANCELLED: &str = "Focus changed or the request was cancelled. No command sent.";

fn same_window(api: &impl Platform, expected: &Window) -> Result<(), String> {
    if api.identify(expected.handle)? != *expected {
        return Err(CHANGED.into());
    }
    Ok(())
}

fn catalog(api: &impl Platform, target: Window) -> ResultMessage {
    let commands = menu::scan(api, target.menu)?;
    same_window(api, &target)?;
    Ok(Reply::Catalog(Catalog { target, commands }))
}

fn verify(api: &impl Platform, target: &Window, chosen: &Command) -> Result<(), String> {
    same_window(api, target)?;
    if chosen.status != Status::Ready || !menu::scan(api, target.menu)?.contains(chosen) {
        return Err(CHANGED.into());
    }
    same_window(api, target)
}

fn perform(
    api: &impl Platform,
    own: isize,
    request: Request,
    current: impl Fn() -> bool,
) -> ResultMessage {
    let (target, chosen) = match request {
        Request::Inspect(hwnd) => {
            if hwnd == 0 || hwnd == own {
                return Err(
                    "Focus the app you want to search before pressing the shortcut.".into(),
                );
            }
            return catalog(api, api.identify(hwnd)?);
        }
        Request::Refresh(target) => {
            same_window(api, &target)?;
            return catalog(api, target);
        }
        Request::Return(target) => {
            same_window(api, &target)?;
            (target, None)
        }
        Request::Invoke(target, command) => {
            verify(api, &target, &command)?;
            (target, Some(command))
        }
    };
    if own == 0 || api.foreground() != own || !current() {
        return Err(CANCELLED.into());
    }
    api.focus(target.handle)?;
    let Some(chosen) = chosen else {
        return Ok(Reply::Returned);
    };
    // Activation can rebuild the menu or change availability. Never dispatch from the old list.
    verify(api, &target, &chosen)?;
    if api.foreground() != target.handle || !current() {
        return Err(CANCELLED.into());
    }
    api.dispatch(&target, chosen.id)?;
    Ok(Reply::Sent)
}

pub struct Worker {
    sender: Sender<(usize, Request)>,
    generation: Arc<AtomicUsize>,
    output: Arc<Latest<(usize, ResultMessage)>>,
}

impl Worker {
    pub fn start(ctx: &egui::Context, own: isize) -> io::Result<Self> {
        let generation = Arc::new(AtomicUsize::new(0));
        let output = Latest::new(ctx);
        let (sender, receiver) = mpsc::channel();
        let latest = generation.clone();
        let post = output.clone();
        thread::Builder::new()
            .name("Invoke menus".into())
            .spawn(move || {
                while let Ok((number, request)) = receiver.recv() {
                    let current = || latest.load(Ordering::SeqCst) == number;
                    if current() {
                        let result = perform(&Windows, own, request, current);
                        if current() {
                            post.post((number, result));
                        }
                    }
                }
            })?;
        Ok(Self {
            sender,
            generation,
            output,
        })
    }

    pub fn submit(&self, request: Request) -> Result<(), String> {
        let number = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.sender
            .send((number, request))
            .map_err(|_| "The menu reader stopped. Restart Invoke.".into())
    }

    pub fn take(&self) -> Option<ResultMessage> {
        let (number, reply) = self.output.take()?;
        (self.generation.load(Ordering::SeqCst) == number).then_some(reply)
    }

    pub fn cancel(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.output.take();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests;
