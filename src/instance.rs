// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::fs::{self, File, TryLockError};
use std::path::Path;
use std::sync::mpsc::Receiver;

use eframe::egui;

const LOCK: &str = "instance.lock";

pub struct Instance {
    lock: Option<File>,
    raises: Option<Receiver<Option<String>>>,
    #[cfg(target_os = "linux")]
    _bus: Option<zbus::blocking::Connection>,
}

pub fn claim(folder: &Path) -> Option<Instance> {
    let _ = fs::create_dir_all(folder);
    let path = folder.join(LOCK);
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .ok();
    if let Some(file) = &lock
        && let Err(TryLockError::WouldBlock) = file.try_lock()
    {
        let running = fs::read_to_string(&path).unwrap_or_default();
        if !raise(running.trim()) {
            eprintln!("Zirbe is already running");
        }
        return None;
    }
    Some(Instance {
        lock,
        raises: None,
        #[cfg(target_os = "linux")]
        _bus: None,
    })
}

impl Instance {
    pub fn listen(mut self, ctx: &egui::Context) -> Instance {
        #[cfg(target_os = "linux")]
        if let Some((bus, raises)) = linux::listen(ctx.clone()) {
            if let (Some(lock), Some(name)) = (&self.lock, bus.unique_name()) {
                let _ = lock.set_len(0);
                let _ = std::io::Write::write_all(&mut &*lock, name.as_bytes());
            }
            self._bus = Some(bus);
            self.raises = Some(raises);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = ctx;
        self
    }

    pub fn raised(&self) -> Option<Option<String>> {
        self.raises.as_ref()?.try_recv().ok()
    }
}

#[cfg(target_os = "linux")]
fn raise(running: &str) -> bool {
    !running.is_empty() && linux::raise(running).is_ok()
}

#[cfg(not(target_os = "linux"))]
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
