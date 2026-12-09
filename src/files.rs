// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;
use zirbe_store::{Outgoing, Reply};

pub const LARGE: usize = 25 * 1024 * 1024;

pub fn private(kind: &str) -> Result<PathBuf, String> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let directory = crate::paths::work_dir()
        .join(kind)
        .join(format!("{}-{stamp}", std::process::id()));
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(&directory)
        .map_err(|error| format!("{} could not be created: {error}", directory.display()))?;
    Ok(directory)
}

/// Removes the working folders that earlier runs of Zirbe left behind,
/// leaving those of another Zirbe still running.
pub fn clear() {
    sweep(&crate::paths::work_dir(), std::process::id(), running);
    if let Some(former) = crate::paths::former_work_dir() {
        sweep(&former, std::process::id(), running);
        for kind in fs::read_dir(&former).into_iter().flatten().flatten() {
            let _ = fs::remove_dir(kind.path());
        }
        let _ = fs::remove_dir(&former);
    }
}

/// Removes the folders under `root`'s kinds that belong to a process other
/// than one `running`, or to an earlier process that had this one's ID.
fn sweep(root: &Path, own: u32, running: impl Fn(u32) -> bool) {
    let Ok(kinds) = fs::read_dir(root) else {
        return;
    };
    for kind in kinds.flatten() {
        let Ok(folders) = fs::read_dir(kind.path()) else {
            continue;
        };
        for folder in folders.flatten() {
            let pid = folder
                .file_name()
                .to_str()
                .and_then(|name| name.split('-').next()?.parse::<u32>().ok());
            if pid.is_none_or(|pid| pid == own || !running(pid)) {
                let _ = fs::remove_dir_all(folder.path());
            }
        }
    }
}

#[cfg(target_os = "linux")]
fn running(pid: u32) -> bool {
    Path::new("/proc").join(pid.to_string()).exists()
}

#[cfg(target_os = "windows")]
fn running(pid: u32) -> bool {
    crate::win32::running(pid)
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
fn running(_pid: u32) -> bool {
    true
}

fn file_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | '\0') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_start_matches('.');
    if clean.is_empty() {
        "attachment".into()
    } else {
        clean.into()
    }
}

/// Writes a file to Zirbe's private folder and opens it in its default app,
/// on a thread of its own, since asking for the launch can take most of a
/// second.
pub fn open(name: String, bytes: Vec<u8>) -> Reply {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = sender.send(write_and_open(&name, &bytes));
    });
    receiver
}

fn write_and_open(name: &str, bytes: &[u8]) -> Result<(), String> {
    let path = private("attachments")?.join(zirbe_store::disk_name(name));
    write_marked(&path, bytes)?;
    #[cfg(target_os = "linux")]
    let opened = crate::activation::open(&path);
    #[cfg(not(target_os = "linux"))]
    let opened = open::that_detached(&path);
    opened.map_err(|error| error.to_string())
}

fn write_marked(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::write(path, bytes)
        .map_err(|error| format!("{} could not be written: {error}", path.display()))?;
    mark_from_internet(path);
    Ok(())
}

#[cfg(windows)]
fn mark_from_internet(path: &Path) {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let _ = fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
}

#[cfg(not(windows))]
fn mark_from_internet(_path: &Path) {}

pub fn save(name: String, bytes: Vec<u8>) -> Reply {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let chosen = rfd::FileDialog::new()
            .set_file_name(zirbe_store::disk_name(&name))
            .save_file();
        let result = match chosen {
            None => Ok(()),
            Some(path) => write_marked(&path, &bytes),
        };
        let _ = sender.send(result);
    });
    receiver
}

pub fn pick() -> Receiver<Vec<Outgoing>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let chosen = rfd::FileDialog::new().pick_files().unwrap_or_default();
        let _ = sender.send(chosen.iter().filter_map(|path| read(path)).collect());
    });
    receiver
}

fn read(path: &Path) -> Option<Outgoing> {
    Some(Outgoing {
        name: file_name(&path.file_name()?.to_string_lossy()),
        bytes: fs::read(path).ok()?,
    })
}

pub fn dropped(ctx: &egui::Context) -> Vec<egui::DroppedFileHandle> {
    ctx.input(|input| input.raw.dropped_files.clone())
}

/// Reads dropped files on a thread of their own, so a large one does not
/// freeze the window, and sends them after the `earlier` files still being
/// read.
pub fn read_dropped(
    dropped: Vec<egui::DroppedFileHandle>,
    earlier: Option<Receiver<Vec<Outgoing>>>,
) -> Receiver<Vec<Outgoing>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut files = earlier
            .and_then(|earlier| earlier.recv().ok())
            .unwrap_or_default();
        files.extend(dropped.iter().filter_map(|file| {
            Some(Outgoing {
                name: file_name(&file.path().file_name()?.to_string_lossy()),
                bytes: file.bytes().ok()?,
            })
        }));
        let _ = sender.send(files);
    });
    receiver
}

pub fn size(files: &[Outgoing]) -> usize {
    files.iter().map(|file| file.bytes.len()).sum()
}

#[cfg(test)]
mod tests {
    #[cfg(not(windows))]
    use super::mark_from_internet;
    use super::{file_name, read_dropped, sweep, write_marked};

    fn scratch(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("zirbe-mark-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        folder
    }

    #[test]
    fn a_written_file_holds_its_bytes() {
        let folder = scratch("bytes");
        let path = folder.join("report.pdf");
        write_marked(&path, b"data").expect("written");
        assert_eq!(std::fs::read(&path).expect("read"), b"data");
        let _ = std::fs::remove_dir_all(folder);
    }

    #[cfg(not(windows))]
    #[test]
    fn marking_a_file_off_windows_changes_nothing() {
        let folder = scratch("noop");
        let path = folder.join("report.pdf");
        mark_from_internet(&path);
        assert!(!path.exists());
        assert_eq!(std::fs::read_dir(&folder).expect("dir").count(), 0);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[cfg(windows)]
    #[test]
    fn a_written_file_carries_the_mark_of_the_web() {
        let folder = scratch("zone");
        let path = folder.join("report.pdf");
        write_marked(&path, b"data").expect("written");
        let stream = std::fs::read_to_string(format!("{}:Zone.Identifier", path.display()))
            .expect("the zone stream");
        assert!(stream.contains("ZoneId=3"));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_picked_file_keeps_its_own_name() {
        for name in [
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}.jpg",
            "Meeting 10:30.pdf",
            "CON.txt",
            "Grüße.pdf",
        ] {
            assert_eq!(file_name(name), name);
        }
        assert_eq!(file_name("../../.bashrc"), "_.._.bashrc");
        assert_eq!(file_name("..."), "attachment");
    }

    #[test]
    fn a_new_process_leaves_the_folders_of_one_still_running() {
        let root = std::env::temp_dir().join(format!("zirbe-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for name in ["open/100-1", "open/200-1", "voice/200-2", "voice/300-5"] {
            std::fs::create_dir_all(root.join(name)).expect("a folder");
        }
        sweep(&root, 300, |pid| pid == 200 || pid == 300);
        let left = |kind: &str| -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(root.join(kind))
                .map(|entries| {
                    entries
                        .flatten()
                        .map(|entry| entry.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            names.sort();
            names
        };
        assert_eq!(left("open"), ["200-1"]);
        assert_eq!(left("voice"), ["200-2"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[derive(Debug)]
    struct Dropped(std::path::PathBuf);

    impl eframe::egui::DroppedFile for Dropped {
        fn path(&self) -> &std::path::Path {
            &self.0
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|error| error.to_string())
        }
    }

    #[test]
    fn dropped_files_follow_the_ones_already_being_read() {
        let folder = std::env::temp_dir().join(format!("zirbe-drop-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let path = folder.join("notes.txt");
        std::fs::write(&path, b"hi").expect("a file");
        let (earlier, picked) = std::sync::mpsc::channel();
        let read = read_dropped(vec![std::sync::Arc::new(Dropped(path))], Some(picked));
        earlier
            .send(vec![zirbe_store::Outgoing {
                name: "picked.pdf".into(),
                bytes: vec![1],
            }])
            .expect("the picked files");
        let files = read.recv().expect("the files");
        let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["picked.pdf", "notes.txt"]);
        assert_eq!(files[1].bytes, b"hi");
        let _ = std::fs::remove_dir_all(folder);
    }
}
