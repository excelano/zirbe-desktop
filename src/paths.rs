// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::path::{Path, PathBuf};

const FOLDER: &str = "zirbe";

pub fn config_dir() -> PathBuf {
    match package() {
        Some(package) => package.cache.join("Roaming").join(FOLDER),
        None => profile_config_dir(),
    }
}

pub fn cache_dir() -> PathBuf {
    match package() {
        Some(package) => package.cache.join("Local").join(FOLDER),
        None => profile_cache_dir(),
    }
}

pub fn work_dir() -> PathBuf {
    match package() {
        Some(package) => package.temp.join(FOLDER),
        None => profile_work_dir(),
    }
}

pub fn former_work_dir() -> Option<PathBuf> {
    package().map(|_| profile_work_dir())
}

fn profile_config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join(FOLDER)
}

fn profile_cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_default().join(FOLDER)
}

fn profile_work_dir() -> PathBuf {
    dirs::runtime_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(FOLDER)
}

struct Package {
    cache: PathBuf,
    temp: PathBuf,
}

#[cfg(target_os = "windows")]
fn package() -> Option<&'static Package> {
    use std::sync::OnceLock;
    use windows::Storage::{ApplicationData, StorageFolder};
    fn path(folder: windows::core::Result<StorageFolder>) -> Option<PathBuf> {
        Some(PathBuf::from(folder.ok()?.Path().ok()?.to_os_string()))
    }
    static PACKAGE: OnceLock<Option<Package>> = OnceLock::new();
    PACKAGE
        .get_or_init(|| {
            let data = ApplicationData::Current().ok()?;
            Some(Package {
                cache: path(data.LocalCacheFolder())?,
                temp: path(data.TemporaryFolder())?,
            })
        })
        .as_ref()
}

#[cfg(not(target_os = "windows"))]
fn package() -> Option<&'static Package> {
    None
}

pub fn move_into_package() {
    if package().is_none() {
        return;
    }
    move_entries(&profile_config_dir(), &config_dir());
    move_entries(&profile_cache_dir(), &cache_dir());
}

fn move_entries(from: &Path, to: &Path) {
    if !from.is_dir() {
        return;
    }
    if !to.exists()
        && to
            .parent()
            .is_some_and(|parent| std::fs::create_dir_all(parent).is_ok())
        && std::fs::rename(from, to).is_ok()
    {
        return;
    }
    let Ok(entries) = std::fs::read_dir(from) else {
        return;
    };
    if std::fs::create_dir_all(to).is_err() {
        return;
    }
    for entry in entries.flatten() {
        let target = to.join(entry.file_name());
        if !target.exists() {
            let _ = std::fs::rename(entry.path(), target);
        }
    }
    let _ = std::fs::remove_dir(from);
}

#[cfg(test)]
mod tests {
    use super::move_entries;
    use std::fs;

    #[test]
    fn moves_what_the_target_lacks_and_keeps_what_it_holds() {
        let root = std::env::temp_dir().join(format!("zirbe-paths-{}", std::process::id()));
        let from = root.join("profile");
        let to = root.join("package");
        fs::create_dir_all(from.join("attachments")).unwrap();
        fs::write(from.join("account.json"), "old").unwrap();
        fs::write(from.join("attachments").join("a.pdf"), "pdf").unwrap();
        fs::write(from.join("instance.lock"), "old lock").unwrap();
        fs::create_dir_all(&to).unwrap();
        fs::write(to.join("instance.lock"), "new lock").unwrap();

        move_entries(&from, &to);

        assert_eq!(fs::read_to_string(to.join("account.json")).unwrap(), "old");
        assert_eq!(
            fs::read_to_string(to.join("attachments").join("a.pdf")).unwrap(),
            "pdf"
        );
        assert_eq!(
            fs::read_to_string(to.join("instance.lock")).unwrap(),
            "new lock"
        );
        assert!(!from.join("account.json").exists());
        assert!(from.join("instance.lock").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn removes_the_old_folder_once_it_is_empty() {
        let root = std::env::temp_dir().join(format!("zirbe-paths-empty-{}", std::process::id()));
        let from = root.join("profile");
        let to = root.join("package");
        fs::create_dir_all(&from).unwrap();
        fs::write(from.join("account.json"), "old").unwrap();

        move_entries(&from, &to);

        assert!(!from.exists());
        assert!(to.join("account.json").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_missing_old_folder_changes_nothing() {
        let root = std::env::temp_dir().join(format!("zirbe-paths-none-{}", std::process::id()));
        move_entries(&root.join("profile"), &root.join("package"));
        assert!(!root.exists());
    }
}
