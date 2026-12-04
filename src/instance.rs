// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

const LOCK: &str = "instance.lock";
/// How a second launch reaches the running one. It sits beside the lock
/// rather than in it, because a lock on Windows keeps every other process
/// from reading the file.
const RUNNING: &str = "instance.running";

pub struct Instance {
    _lock: Option<File>,
    #[cfg_attr(
        not(any(target_os = "linux", target_os = "windows")),
        expect(dead_code, reason = "recorded only where a launch can be raised")
    )]
    running: PathBuf,
    raises: Option<Receiver<Option<String>>>,
    #[cfg(target_os = "linux")]
    _bus: Option<zbus::blocking::Connection>,
}

pub fn claim(folder: &Path) -> Option<Instance> {
    let _ = fs::create_dir_all(folder);
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder.join(LOCK))
        .ok();
    let running = folder.join(RUNNING);
    if let Some(file) = &lock
        && let Err(TryLockError::WouldBlock) = file.try_lock()
    {
        let recorded = fs::read_to_string(&running).unwrap_or_default();
        if !raise(recorded.trim()) {
            eprintln!("Zirbe is already running");
        }
        return None;
    }
    let _ = fs::write(&running, "");
    Some(Instance {
        _lock: lock,
        running,
        raises: None,
        #[cfg(target_os = "linux")]
        _bus: None,
    })
}

impl Instance {
    #[cfg_attr(
        not(target_os = "linux"),
        expect(unused_mut, reason = "set only on Linux")
    )]
    pub fn listen(mut self, cc: &eframe::CreationContext<'_>) -> Instance {
        #[cfg(target_os = "linux")]
        if let Some((bus, raises)) = linux::listen(cc.egui_ctx.clone()) {
            if let Some(name) = bus.unique_name() {
                self.record(name.as_str());
            }
            self._bus = Some(bus);
            self.raises = Some(raises);
        }
        #[cfg(target_os = "windows")]
        if let Some(window) = crate::win32::window(cc) {
            self.record(&format!("{} {window}", std::process::id()));
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        let _ = cc;
        self
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    fn record(&self, running: &str) {
        let _ = fs::write(&self.running, running);
    }

    pub fn raised(&self) -> Option<Option<String>> {
        self.raises.as_ref()?.try_recv().ok()
    }
}

#[cfg(target_os = "linux")]
fn raise(running: &str) -> bool {
    !running.is_empty() && linux::raise(running).is_ok()
}

#[cfg(target_os = "windows")]
fn raise(running: &str) -> bool {
    let Some((process, window)) = running.split_once(' ') else {
        return false;
    };
    match (process.parse(), window.parse()) {
        (Ok(process), Ok(window)) => crate::win32::raise(process, window),
        _ => false,
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn raise(_running: &str) -> bool {
    false
}

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::mpsc::{self, Receiver, Sender};

    use eframe::egui;
    use zbus::blocking::Connection;

    const PATH: &str = "/com/excelano/Zirbe";
    const INTERFACE: &str = "com.excelano.Zirbe";

    struct Raiser {
        raises: Sender<Option<String>>,
        ctx: egui::Context,
    }

    #[zbus::interface(name = "com.excelano.Zirbe")]
    impl Raiser {
        fn raise(&self, token: String) {
            let _ = self.raises.send((!token.is_empty()).then_some(token));
            self.ctx.request_repaint();
        }
    }

    pub fn listen(ctx: egui::Context) -> Option<(Connection, Receiver<Option<String>>)> {
        let (raises, receiver) = mpsc::channel();
        let bus = zbus::blocking::connection::Builder::session()
            .ok()?
            .serve_at(PATH, Raiser { raises, ctx })
            .ok()?
            .build()
            .ok()?;
        Some((bus, receiver))
    }

    pub fn raise(running: &str) -> zbus::Result<()> {
        let token = std::env::var("XDG_ACTIVATION_TOKEN")
            .or_else(|_| std::env::var("DESKTOP_STARTUP_ID"))
            .unwrap_or_default();
        Connection::session()?.call_method(
            Some(running),
            PATH,
            Some(INTERFACE),
            "Raise",
            &(token,),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::claim;

    #[test]
    fn a_second_claim_on_a_profile_is_refused_until_the_first_ends() {
        let folder = std::env::temp_dir().join(format!("zirbe-instance-{}", std::process::id()));
        let first = claim(&folder).expect("the first claim");
        assert!(claim(&folder).is_none());
        drop(first);
        assert!(claim(&folder).is_some());
        let _ = std::fs::remove_dir_all(folder);
    }
}
