// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use crate::warnings::{code_point, is_format};

pub const MOST_ENTRIES: usize = 10_000;
pub const LONGEST_NAME: usize = 1_024;
pub const LONGEST_FILE_NAME: usize = 255;
pub const EMPTY_NAME: &str = "attachment";
pub const RESERVED: &str = ":<>\"|?*/\\";
pub const DEVICES: &[&str] = &["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
pub const NUMBERED_DEVICES: &[&str] = &["COM", "LPT"];
pub const DEVICE_NUMBERS: &[&str] = &[
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "\u{B9}", "\u{B2}", "\u{B3}",
];
pub const PROGRAM_INSIDE: &str = "This archive holds a program: {entry}.";
pub const HIDDEN_TYPE: &str = "The name hides its real type.";
pub const HIDDEN_EXTENSION: &str = "The name hides its real type: it ends in .{extension}.";
pub const ZIP_STARTS: &[&[u8]] = &[b"PK\x03\x04", b"PK\x05\x06"];
pub const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";
pub const DESKTOP_ENTRY: &[u8] = b"[Desktop Entry]";
pub const HTML_STARTS: &[&[u8]] = &[
    b"<!doctype html",
    b"<html",
    b"<head",
    b"<title",
    b"<script",
    b"<iframe",
    b"<h1",
    b"<div",
    b"<font",
    b"<table",
    b"<a ",
    b"<style",
    b"<body",
    b"<br",
    b"<p",
    b"<!--",
];
pub const CONTENT_TYPES: &str = "[Content_Types].xml";
pub const MIMETYPE: &str = "mimetype";
pub const VBA_PROJECT: &str = "vbaProject.bin";
pub const ODF_MACRO_FOLDERS: &[&str] = &["Basic/", "Scripts/", "Basic\\", "Scripts\\"];
const END_RECORD: usize = 22;
pub const END_SEARCH: usize = END_RECORD + u16::MAX as usize;
const DIRECTORY_RECORD: usize = 46;
pub const COMPOUND_FILE: &[u8] = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1";
const ENCRYPTED: usize = 1;
const UTF8_NAME: usize = 1 << 11;
const UNICODE_PATH: usize = 0x7075;

pub const PROGRAM_EXTENSIONS: &[(&str, Reason)] = &[
    ("accda", Reason::WindowsProgram),
    ("accdb", Reason::WindowsProgram),
    ("accde", Reason::WindowsProgram),
    ("accdr", Reason::WindowsProgram),
    ("accdt", Reason::WindowsProgram),
    ("ade", Reason::WindowsProgram),
    ("adp", Reason::WindowsProgram),
    ("application", Reason::WindowsProgram),
    ("appref-ms", Reason::WindowsProgram),
    ("com", Reason::WindowsProgram),
    ("cpl", Reason::WindowsProgram),
    ("diagcab", Reason::WindowsProgram),
    ("exe", Reason::WindowsProgram),
    ("fxp", Reason::WindowsProgram),
    ("gadget", Reason::WindowsProgram),
    ("mad", Reason::WindowsProgram),
    ("maf", Reason::WindowsProgram),
    ("mag", Reason::WindowsProgram),
    ("mam", Reason::WindowsProgram),
    ("maq", Reason::WindowsProgram),
    ("mar", Reason::WindowsProgram),
    ("mas", Reason::WindowsProgram),
    ("mat", Reason::WindowsProgram),
    ("mau", Reason::WindowsProgram),
    ("mav", Reason::WindowsProgram),
    ("maw", Reason::WindowsProgram),
    ("mda", Reason::WindowsProgram),
    ("mdb", Reason::WindowsProgram),
    ("mde", Reason::WindowsProgram),
    ("mdt", Reason::WindowsProgram),
    ("mdw", Reason::WindowsProgram),
    ("mdz", Reason::WindowsProgram),
    ("msc", Reason::WindowsProgram),
    ("pif", Reason::WindowsProgram),
    ("prg", Reason::WindowsProgram),
    ("scr", Reason::WindowsProgram),
    ("xbap", Reason::WindowsProgram),
    ("xll", Reason::WindowsProgram),
    ("appimage", Reason::LinuxProgram),
    ("run", Reason::LinuxProgram),
    ("app", Reason::MacProgram),
    ("ipa", Reason::MacProgram),
    ("applescript", Reason::Script),
    ("asp", Reason::Script),
    ("aspx", Reason::Script),
    ("bas", Reason::Script),
    ("bash", Reason::Script),
    ("bat", Reason::Script),
    ("bgi", Reason::Script),
    ("cdxml", Reason::Script),
    ("chm", Reason::Script),
    ("class", Reason::Script),
    ("cmd", Reason::Script),
    ("cnt", Reason::Script),
    ("command", Reason::Script),
    ("csh", Reason::Script),
    ("fish", Reason::Script),
    ("hlp", Reason::Script),
    ("hpj", Reason::Script),
    ("hta", Reason::Script),
    ("htc", Reason::Script),
    ("its", Reason::Script),
    ("jar", Reason::Script),
    ("js", Reason::Script),
    ("jse", Reason::Script),
    ("ksh", Reason::Script),
    ("mcf", Reason::Script),
    ("msh", Reason::Script),
    ("msh1", Reason::Script),
    ("msh1xml", Reason::Script),
    ("msh2", Reason::Script),
    ("msh2xml", Reason::Script),
    ("mshxml", Reason::Script),
    ("pl", Reason::Script),
    ("ps1", Reason::Script),
    ("ps1xml", Reason::Script),
    ("ps2", Reason::Script),
    ("ps2xml", Reason::Script),
    ("psc1", Reason::Script),
    ("psc2", Reason::Script),
    ("psd1", Reason::Script),
    ("psdm1", Reason::Script),
    ("psm1", Reason::Script),
    ("py", Reason::Script),
    ("pyc", Reason::Script),
    ("pyo", Reason::Script),
    ("pyw", Reason::Script),
    ("pyz", Reason::Script),
    ("pyzw", Reason::Script),
    ("rb", Reason::Script),
    ("scpt", Reason::Script),
    ("scptd", Reason::Script),
    ("sct", Reason::Script),
    ("sh", Reason::Script),
    ("shb", Reason::Script),
    ("shortcut", Reason::Script),
    ("shs", Reason::Script),
    ("tool", Reason::Script),
    ("vb", Reason::Script),
    ("vbe", Reason::Script),
    ("vbp", Reason::Script),
    ("vbs", Reason::Script),
    ("vsmacros", Reason::Script),
    ("vsw", Reason::Script),
    ("workflow", Reason::Script),
    ("ws", Reason::Script),
    ("wsc", Reason::Script),
    ("wsf", Reason::Script),
    ("wsh", Reason::Script),
    ("zsh", Reason::Script),
    ("appcontent-ms", Reason::Shortcut),
    ("asx", Reason::Shortcut),
    ("grp", Reason::Shortcut),
    ("library-ms", Reason::Shortcut),
    ("lnk", Reason::Shortcut),
    ("scf", Reason::Shortcut),
    ("searchconnector-ms", Reason::Shortcut),
    ("settingcontent-ms", Reason::Shortcut),
    ("url", Reason::Shortcut),
    ("website", Reason::Shortcut),
    ("xnk", Reason::Shortcut),
    ("desktop", Reason::Launcher),
    ("jnlp", Reason::Launcher),
    ("terminal", Reason::Launcher),
    ("wsb", Reason::Launcher),
    ("apk", Reason::Installer),
    ("appinstaller", Reason::Installer),
    ("appx", Reason::Installer),
    ("appxbundle", Reason::Installer),
    ("deb", Reason::Installer),
    ("flatpak", Reason::Installer),
    ("flatpakref", Reason::Installer),
    ("inf", Reason::Installer),
    ("mpkg", Reason::Installer),
    ("msi", Reason::Installer),
    ("msix", Reason::Installer),
    ("msixbundle", Reason::Installer),
    ("msp", Reason::Installer),
    ("mst", Reason::Installer),
    ("msu", Reason::Installer),
    ("osd", Reason::Installer),
    ("pkg", Reason::Installer),
    ("printerexport", Reason::Installer),
    ("rpm", Reason::Installer),
    ("snap", Reason::Installer),
    ("webpnp", Reason::Installer),
    ("dmg", Reason::DiskImage),
    ("img", Reason::DiskImage),
    ("iso", Reason::DiskImage),
    ("vhd", Reason::DiskImage),
    ("vhdx", Reason::DiskImage),
    ("cer", Reason::Profile),
    ("crt", Reason::Profile),
    ("der", Reason::Profile),
    ("ins", Reason::Profile),
    ("isp", Reason::Profile),
    ("mobileconfig", Reason::Profile),
    ("ops", Reason::Profile),
    ("prf", Reason::Profile),
    ("pssc", Reason::Profile),
    ("reg", Reason::Profile),
    ("theme", Reason::Profile),
    ("udl", Reason::Profile),
    ("pcd", Reason::Blocked),
    ("plg", Reason::Blocked),
    ("pst", Reason::Blocked),
    ("tmp", Reason::Blocked),
];

pub const WEB_EXTENSIONS: &[&str] = &[
    "htm", "html", "mht", "mhtml", "shtml", "svg", "svgz", "xht", "xhtml",
];

pub const MACRO_EXTENSIONS: &[&str] = &[
    "doc", "docm", "dot", "dotm", "fodg", "fodp", "fods", "fodt", "pot", "potm", "ppam", "pps",
    "ppsm", "ppt", "pptm", "sldm", "xla", "xlam", "xls", "xlsb", "xlsm", "xlt", "xltm",
];

pub const COMMAND_EXTENSIONS: &[&str] = &["iqy", "one", "slk"];

pub const ARCHIVE_EXTENSIONS: &[&str] = &[
    "7z", "ace", "arj", "bz2", "cab", "gz", "lz", "lzh", "rar", "slpc", "tar", "tbz2", "tgz",
    "txz", "xz", "zip", "zst",
];

pub const EMAIL_EXTENSIONS: &[&str] = &["eml", "emlx", "msg"];

pub const TRUSTED_EXTENSIONS: &[&str] = &[
    "7z", "avi", "bmp", "csv", "doc", "docx", "eml", "gif", "heic", "htm", "html", "jpeg", "jpg",
    "m4a", "mov", "mp3", "mp4", "odp", "ods", "odt", "pdf", "png", "ppt", "pptx", "rar", "rtf",
    "tif", "tiff", "txt", "wav", "xls", "xlsx", "zip",
];

pub const PROGRAM_TYPES: &[(&str, Reason)] = &[
    (
        "application/vnd.microsoft.portable-executable",
        Reason::WindowsProgram,
    ),
    ("application/x-dosexec", Reason::WindowsProgram),
    ("application/x-ms-application", Reason::WindowsProgram),
    ("application/x-msdos-program", Reason::WindowsProgram),
    ("application/x-msdownload", Reason::WindowsProgram),
    ("application/x-elf", Reason::LinuxProgram),
    ("application/x-executable", Reason::LinuxProgram),
    ("application/x-pie-executable", Reason::LinuxProgram),
    ("application/x-mach-binary", Reason::MacProgram),
    ("application/hta", Reason::Script),
    ("application/java-archive", Reason::Script),
    ("application/javascript", Reason::Script),
    ("application/x-bat", Reason::Script),
    ("application/x-csh", Reason::Script),
    ("application/x-javascript", Reason::Script),
    ("application/x-perl", Reason::Script),
    ("application/x-python-code", Reason::Script),
    ("application/x-sh", Reason::Script),
    ("application/x-shellscript", Reason::Script),
    ("text/javascript", Reason::Script),
    ("text/vbscript", Reason::Script),
    ("text/x-python", Reason::Script),
    ("text/x-shellscript", Reason::Script),
    ("application/x-ms-shortcut", Reason::Shortcut),
    ("application/x-desktop", Reason::Launcher),
    ("application/x-java-jnlp-file", Reason::Launcher),
    ("application/vnd.android.package-archive", Reason::Installer),
    ("application/vnd.apple.installer+xml", Reason::Installer),
    ("application/vnd.debian.binary-package", Reason::Installer),
    ("application/x-ms-installer", Reason::Installer),
    ("application/x-msi", Reason::Installer),
    ("application/x-redhat-package-manager", Reason::Installer),
    ("application/x-rpm", Reason::Installer),
    ("application/x-apple-diskimage", Reason::DiskImage),
    ("application/x-iso9660-image", Reason::DiskImage),
    ("application/x-apple-aspen-config", Reason::Profile),
    ("application/x-x509-ca-cert", Reason::Profile),
];

pub const WEB_TYPES: &[&str] = &[
    "application/x-mimearchive",
    "application/xhtml+xml",
    "image/svg+xml",
    "text/html",
];

pub const ARCHIVE_TYPES: &[&str] = &[
    "application/gzip",
    "application/vnd.ms-cab-compressed",
    "application/vnd.rar",
    "application/x-7z-compressed",
    "application/x-bzip2",
    "application/x-compressed",
    "application/x-gtar",
    "application/x-gzip",
    "application/x-rar",
    "application/x-rar-compressed",
    "application/x-tar",
    "application/x-xz",
    "application/x-zip",
    "application/x-zip-compressed",
    "application/zip",
    "application/zstd",
];

pub const EMAIL_TYPES: &[&str] = &[
    "application/vnd.ms-outlook",
    "message/global",
    "message/rfc822",
];

pub const SIGNATURES: &[(&[u8], Reason)] = &[
    (b"MZ", Reason::WindowsProgram),
    (b"\x7FELF", Reason::LinuxProgram),
    (b"\xFE\xED\xFA\xCE", Reason::MacProgram),
    (b"\xFE\xED\xFA\xCF", Reason::MacProgram),
    (b"\xCE\xFA\xED\xFE", Reason::MacProgram),
    (b"\xCF\xFA\xED\xFE", Reason::MacProgram),
    (b"\xCA\xFE\xBA\xBE", Reason::MacProgram),
    (b"\xCA\xFE\xBA\xBF", Reason::MacProgram),
    (b"#!", Reason::Script),
    (b"\x4C\x00\x00\x00\x01\x14\x02\x00", Reason::Shortcut),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    Ordinary,
    Risky,
    WebPage,
    Program,
}

impl Group {
    pub fn name(self) -> &'static str {
        match self {
            Group::Ordinary => "ordinary",
            Group::Risky => "risky",
            Group::WebPage => "webPage",
            Group::Program => "program",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    WindowsProgram,
    LinuxProgram,
    MacProgram,
    Script,
    Shortcut,
    Launcher,
    Installer,
    DiskImage,
    Profile,
    Blocked,
    WebPage,
    Macros,
    Commands,
    Archive,
    Email,
    Unlisted,
    Encrypted,
    Ordinary,
}

impl Reason {
    pub fn text(&self) -> &'static str {
        match self {
            Reason::WindowsProgram => "This is a Windows program.",
            Reason::LinuxProgram => "This is a Linux program.",
            Reason::MacProgram => "This is a Mac or iPhone app.",
            Reason::Script => "This is a script or other program that runs on its own.",
            Reason::Shortcut => "This is a shortcut that can start a program.",
            Reason::Launcher => "This is a launcher that can start a program.",
            Reason::Installer => "This is an installer that adds programs to a device.",
            Reason::DiskImage => "This is a disk image, which can hold programs.",
            Reason::Profile => "This file can change a device's settings.",
            Reason::Blocked => {
                "Mail programs block this kind of file because it can be used to run code."
            }
            Reason::WebPage => "This is a web page.",
            Reason::Macros => "This document can run macros.",
            Reason::Commands => "This document can run commands or open other files.",
            Reason::Archive => "Zirbe can't check what's inside this archive.",
            Reason::Email => "Zirbe can't check what's inside this attached email.",
            Reason::Unlisted => "Zirbe can't read the list of files in this archive.",
            Reason::Encrypted => "This archive is locked, so Zirbe can't check what's inside it.",
            Reason::Ordinary => "This is an ordinary file.",
        }
    }

    pub fn group(self) -> Group {
        match self {
            Reason::WebPage => Group::WebPage,
            Reason::Macros
            | Reason::Commands
            | Reason::Archive
            | Reason::Email
            | Reason::Unlisted
            | Reason::Encrypted => Group::Risky,
            Reason::Ordinary => Group::Ordinary,
            _ => Group::Program,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub group: Group,
    pub reason: Reason,
    pub inside: Option<String>,
}

impl Verdict {
    pub fn text(&self) -> String {
        match &self.inside {
            Some(entry) => PROGRAM_INSIDE.replace("{entry}", &shown_name(entry)),
            None => self.reason.text().to_string(),
        }
    }

    fn raised(self, other: Verdict) -> Verdict {
        if other.group > self.group {
            other
        } else {
            self
        }
    }
}

impl From<Reason> for Verdict {
    fn from(reason: Reason) -> Verdict {
        Verdict {
            group: reason.group(),
            reason,
            inside: None,
        }
    }
}

pub fn by_name(name: &str, mime: &str) -> Verdict {
    let by_extension =
        real_extension(name).map_or(Reason::Ordinary, |extension| extension_reason(&extension));
    let essence = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let by_type = looked_up(
        &essence,
        PROGRAM_TYPES,
        &[
            (WEB_TYPES, Reason::WebPage),
            (ARCHIVE_TYPES, Reason::Archive),
            (EMAIL_TYPES, Reason::Email),
        ],
    );
    Verdict::from(by_extension).raised(by_type.into())
}

fn extension_reason(extension: &str) -> Reason {
    looked_up(
        extension,
        PROGRAM_EXTENSIONS,
        &[
            (WEB_EXTENSIONS, Reason::WebPage),
            (MACRO_EXTENSIONS, Reason::Macros),
            (COMMAND_EXTENSIONS, Reason::Commands),
            (ARCHIVE_EXTENSIONS, Reason::Archive),
            (EMAIL_EXTENSIONS, Reason::Email),
        ],
    )
}

/// An entry is judged as its name is written and as an unzip tool keeps it,
/// leading dots and all, since `.exe` alone still runs.
fn entry_verdict(name: &str) -> Verdict {
    let kept: String = name.chars().filter(|&c| !is_format(c)).collect();
    let unzipped = kept
        .trim_end_matches(|c: char| c == '.' || c.is_whitespace())
        .rsplit_once('.')
        .map_or(Reason::Ordinary, |(_, extension)| {
            extension_reason(&folded(extension))
        });
    by_name(name, "").raised(unzipped.into())
}

fn looked_up(key: &str, programs: &[(&str, Reason)], others: &[(&[&str], Reason)]) -> Reason {
    programs
        .iter()
        .find(|(program, _)| *program == key)
        .map(|(_, reason)| *reason)
        .or_else(|| {
            others
                .iter()
                .find(|(table, _)| table.contains(&key))
                .map(|(_, reason)| *reason)
        })
        .unwrap_or(Reason::Ordinary)
}

pub fn by_bytes(name: &str, mime: &str, bytes: &[u8]) -> Verdict {
    let named = by_name(name, mime);
    let found = contents(bytes);
    let verdict = if found.group >= named.group {
        found
    } else {
        named
    };
    if bytes.starts_with(COMPOUND_FILE) {
        verdict.raised(Reason::Macros.into())
    } else {
        verdict
    }
}

fn contents(bytes: &[u8]) -> Verdict {
    let signed = Verdict::from(signature(bytes));
    let zip = ZIP_STARTS.iter().any(|start| bytes.starts_with(start)) || end_record(bytes).is_ok();
    if !zip {
        return signed;
    }
    let listed = by_listing(bytes);
    if listed.group >= signed.group {
        listed
    } else {
        signed
    }
}

fn signature(bytes: &[u8]) -> Reason {
    if let Some((_, reason)) = SIGNATURES
        .iter()
        .find(|(start, _)| bytes.starts_with(start))
    {
        return *reason;
    }
    let text = bytes.strip_prefix(BYTE_ORDER_MARK).unwrap_or(bytes);
    let text = &text[text.iter().take_while(|b| b.is_ascii_whitespace()).count()..];
    let opens = |start: &[u8]| {
        text.get(..start.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(start))
    };
    if text.starts_with(DESKTOP_ENTRY) {
        Reason::Launcher
    } else if HTML_STARTS.iter().any(|start| opens(start)) {
        Reason::WebPage
    } else {
        Reason::Ordinary
    }
}

fn by_listing(bytes: &[u8]) -> Verdict {
    let Ok(entries) = zip_entries(bytes) else {
        return Reason::Unlisted.into();
    };
    if let Some((inside, reason)) = entries
        .iter()
        .flat_map(Entry::names)
        .find_map(program_inside)
    {
        return Verdict {
            inside: Some(inside.to_string()),
            ..reason.into()
        };
    }
    if entries.iter().any(|entry| entry.encrypted) {
        return Reason::Encrypted.into();
    }
    let named = |wanted: &str| {
        entries
            .iter()
            .any(|entry| entry.name.eq_ignore_ascii_case(wanted))
    };
    let under = |folder: &str| {
        entries.iter().flat_map(Entry::names).any(|name| {
            name.get(..folder.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(folder))
        })
    };
    let office_macros = entries.iter().flat_map(Entry::names).any(|name| {
        name.rsplit(['/', '\\'])
            .next()
            .is_some_and(|file| file.eq_ignore_ascii_case(VBA_PROJECT))
    });
    let kind = if named(CONTENT_TYPES) {
        if office_macros {
            Reason::Macros
        } else {
            Reason::Ordinary
        }
    } else if named(MIMETYPE) {
        if ODF_MACRO_FOLDERS.iter().any(|folder| under(folder)) {
            Reason::Macros
        } else {
            Reason::Ordinary
        }
    } else {
        Reason::Archive
    };
    entries
        .iter()
        .flat_map(Entry::names)
        .fold(kind.into(), |found: Verdict, name| {
            let inner = entry_verdict(name);
            if inner.group == Group::Risky {
                found.raised(inner)
            } else {
                found
            }
        })
}

fn program_inside(entry: &str) -> Option<(&str, Reason)> {
    let mut end = 0;
    for part in entry.split(['/', '\\']) {
        end += part.len();
        let verdict = entry_verdict(part);
        if verdict.group == Group::Program {
            return Some((&entry[..end], verdict.reason));
        }
        end += 1;
    }
    None
}

pub(crate) struct Entry {
    pub name: String,
    pub unicode_name: Option<String>,
    pub encrypted: bool,
}

impl Entry {
    fn names(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.name.as_str()).chain(self.unicode_name.as_deref())
    }
}

#[derive(Debug)]
pub(crate) struct Unlisted;

pub(crate) fn zip_entries(bytes: &[u8]) -> Result<Vec<Entry>, Unlisted> {
    let end = end_record(bytes)?;
    let this_disk = number(bytes, end + 4, 2)?;
    let directory_disk = number(bytes, end + 6, 2)?;
    let on_this_disk = number(bytes, end + 8, 2)?;
    let count = number(bytes, end + 10, 2)?;
    let size = number(bytes, end + 12, 4)?;
    let offset = number(bytes, end + 16, 4)?;
    if this_disk != 0
        || directory_disk != 0
        || on_this_disk != count
        || count > MOST_ENTRIES
        || offset.checked_add(size) != Some(end)
    {
        return Err(Unlisted);
    }
    let mut entries = Vec::with_capacity(count);
    let mut at = offset;
    for _ in 0..count {
        if at + DIRECTORY_RECORD > end || !bytes[at..].starts_with(b"PK\x01\x02") {
            return Err(Unlisted);
        }
        let flags = number(bytes, at + 8, 2)?;
        let name_length = number(bytes, at + 28, 2)?;
        let extra_length = number(bytes, at + 30, 2)?;
        let comment_length = number(bytes, at + 32, 2)?;
        let name_start = at + DIRECTORY_RECORD;
        let next = name_start + name_length + extra_length + comment_length;
        if name_length > LONGEST_NAME || next > end {
            return Err(Unlisted);
        }
        let raw = &bytes[name_start..name_start + name_length];
        let name = if flags & UTF8_NAME != 0 {
            String::from_utf8_lossy(raw).into_owned()
        } else {
            raw.iter().map(|&byte| char::from(byte)).collect()
        };
        let extra_start = name_start + name_length;
        entries.push(Entry {
            name,
            unicode_name: unicode_path(&bytes[extra_start..extra_start + extra_length])?,
            encrypted: flags & ENCRYPTED != 0,
        });
        at = next;
    }
    if at != end {
        return Err(Unlisted);
    }
    Ok(entries)
}

fn unicode_path(extra: &[u8]) -> Result<Option<String>, Unlisted> {
    let mut at = 0;
    while at + 4 <= extra.len() {
        let id = number(extra, at, 2)?;
        let size = number(extra, at + 2, 2)?;
        let Some(field) = extra.get(at + 4..at + 4 + size) else {
            break;
        };
        if id == UNICODE_PATH && field.len() > 5 && field[0] == 1 {
            let name = &field[5..];
            if name.len() > LONGEST_NAME {
                return Err(Unlisted);
            }
            return Ok(Some(String::from_utf8_lossy(name).into_owned()));
        }
        at += 4 + size;
    }
    Ok(None)
}

fn end_record(bytes: &[u8]) -> Result<usize, Unlisted> {
    let last = bytes.len().checked_sub(END_RECORD).ok_or(Unlisted)?;
    let first = bytes.len().saturating_sub(END_SEARCH);
    (first..=last)
        .rev()
        .find(|&at| {
            bytes[at..].starts_with(b"PK\x05\x06")
                && number(bytes, at + 20, 2)
                    .is_ok_and(|comment| at + END_RECORD + comment == bytes.len())
        })
        .ok_or(Unlisted)
}

fn number(bytes: &[u8], at: usize, width: usize) -> Result<usize, Unlisted> {
    let field = bytes.get(at..at + width).ok_or(Unlisted)?;
    Ok(field
        .iter()
        .rev()
        .fold(0, |value, &byte| value << 8 | usize::from(byte)))
}

pub fn real_extension(name: &str) -> Option<String> {
    disk_name(name)
        .rsplit_once('.')
        .map(|(_, extension)| folded(extension))
}

fn folded(extension: &str) -> String {
    extension
        .chars()
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn disk_name(name: &str) -> String {
    let trailing = |c: char| c == '.' || c.is_whitespace();
    let kept: String = name.chars().filter(|&c| !is_format(c)).collect();
    let mapped: String = kept
        .trim_end_matches(trailing)
        .chars()
        .map(|c| {
            if c.is_control() || RESERVED.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = mapped.trim_start_matches(|c: char| c == '.' || c.is_whitespace());
    if clean.is_empty() {
        return EMPTY_NAME.into();
    }
    let mut written = clean.to_string();
    loop {
        written = fitted(&written);
        if !device(&written) {
            return written;
        }
        written.insert(0, '_');
    }
}

fn device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let device = stem.to_ascii_uppercase();
    let numbered = NUMBERED_DEVICES.iter().any(|prefix| {
        device
            .strip_prefix(prefix)
            .is_some_and(|number| DEVICE_NUMBERS.contains(&number))
    });
    numbered || DEVICES.contains(&device.as_str())
}

fn fitted(name: &str) -> String {
    let units = |text: &str| (text.len(), text.encode_utf16().count());
    let (bytes, wide) = units(name);
    if bytes <= LONGEST_FILE_NAME && wide <= LONGEST_FILE_NAME {
        return name.to_string();
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty()
                && extension.len() < LONGEST_FILE_NAME - 4
                && extension.encode_utf16().count() < LONGEST_FILE_NAME - 2 =>
        {
            (stem, &name[stem.len()..])
        }
        _ => (name, ""),
    };
    let (mut bytes, mut wide) = units(extension);
    let kept = stem
        .chars()
        .take_while(|c| {
            bytes += c.len_utf8();
            wide += c.len_utf16();
            bytes <= LONGEST_FILE_NAME && wide <= LONGEST_FILE_NAME
        })
        .count();
    let cut: String = stem.chars().take(kept).collect();
    if extension.is_empty() {
        cut.trim_end_matches(|c: char| c == '.' || c.is_whitespace())
            .to_string()
    } else {
        cut + extension
    }
}

pub fn shown_name(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let lone_space = |at: usize| {
        chars[at] == ' '
            && at > 0
            && chars.get(at + 1).is_some_and(|next| !next.is_whitespace())
            && !chars[at - 1].is_whitespace()
    };
    chars
        .iter()
        .enumerate()
        .map(|(at, &c)| {
            if is_format(c) || (c.is_whitespace() && !lone_space(at)) {
                code_point(c)
            } else {
                c.to_string()
            }
        })
        .collect()
}

pub fn hidden_type(name: &str) -> Option<String> {
    misleading(name).then(|| match real_extension(name) {
        Some(extension) => HIDDEN_EXTENSION.replace("{extension}", &shown_name(&extension)),
        None => HIDDEN_TYPE.to_string(),
    })
}

pub fn misleading(name: &str) -> bool {
    if name.chars().any(is_format) || name.ends_with(|c: char| c == '.' || c.is_whitespace()) {
        return true;
    }
    let clean = disk_name(name);
    let Some((stem, extension)) = clean.rsplit_once('.') else {
        return false;
    };
    if !extension.is_ascii() {
        return true;
    }
    let padded = stem.chars().rev().take_while(|c| c.is_whitespace()).count() >= 2;
    let second_extension = stem
        .trim_end()
        .rsplit_once('.')
        .is_some_and(|(_, second)| TRUSTED_EXTENSIONS.contains(&folded(second).as_str()));
    let program = by_name(&clean, "").group == Group::Program;
    padded || (second_extension && program)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENCRYPTED_FLAG: u16 = 1;
    const UTF8_FLAG: u16 = 1 << 11;

    fn zip(entries: &[(&str, u16)]) -> Vec<u8> {
        zip_after(b"", entries)
    }

    fn zip_after(prefix: &[u8], entries: &[(&str, u16)]) -> Vec<u8> {
        let mut bytes = prefix.to_vec();
        let mut directory = Vec::new();
        for (name, flags) in entries {
            let offset = bytes.len() as u32;
            bytes.extend_from_slice(b"PK\x03\x04\x14\x00");
            bytes.extend_from_slice(&flags.to_le_bytes());
            bytes.extend_from_slice(&[0; 18]);
            bytes.extend_from_slice(&(name.len() as u16).to_le_bytes());
            bytes.extend_from_slice(&[0, 0]);
            bytes.extend_from_slice(name.as_bytes());
            directory.extend_from_slice(b"PK\x01\x02\x14\x00\x14\x00");
            directory.extend_from_slice(&flags.to_le_bytes());
            directory.extend_from_slice(&[0; 18]);
            directory.extend_from_slice(&(name.len() as u16).to_le_bytes());
            directory.extend_from_slice(&[0; 12]);
            directory.extend_from_slice(&offset.to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
        }
        let start = bytes.len() as u32;
        bytes.extend_from_slice(&directory);
        bytes.extend_from_slice(&end_record(
            entries.len() as u16,
            directory.len() as u32,
            start,
        ));
        bytes
    }

    fn end_record(count: u16, size: u32, offset: u32) -> Vec<u8> {
        let mut record = b"PK\x05\x06\0\0\0\0".to_vec();
        record.extend_from_slice(&count.to_le_bytes());
        record.extend_from_slice(&count.to_le_bytes());
        record.extend_from_slice(&size.to_le_bytes());
        record.extend_from_slice(&offset.to_le_bytes());
        record.extend_from_slice(&[0, 0]);
        record
    }

    fn listed(name: &str, entries: &[&str]) -> Verdict {
        let entries: Vec<(&str, u16)> = entries.iter().map(|entry| (*entry, 0)).collect();
        by_bytes(name, "", &zip(&entries))
    }

    fn sorted(verdict: Verdict) -> (Group, Reason) {
        (verdict.group, verdict.reason)
    }

    #[test]
    fn each_table_entry_is_lowercase_and_in_one_table() {
        let programs = |table: &[(&'static str, Reason)]| -> Vec<&'static str> {
            table.iter().map(|(key, _)| *key).collect()
        };
        for tables in [
            [
                programs(PROGRAM_EXTENSIONS),
                WEB_EXTENSIONS.to_vec(),
                MACRO_EXTENSIONS.to_vec(),
                COMMAND_EXTENSIONS.to_vec(),
                ARCHIVE_EXTENSIONS.to_vec(),
                EMAIL_EXTENSIONS.to_vec(),
            ]
            .concat(),
            [
                programs(PROGRAM_TYPES),
                WEB_TYPES.to_vec(),
                ARCHIVE_TYPES.to_vec(),
                EMAIL_TYPES.to_vec(),
            ]
            .concat(),
        ] {
            let unique: std::collections::HashSet<_> = tables.iter().collect();
            assert_eq!(unique.len(), tables.len());
            assert!(tables.iter().all(|key| *key == key.to_ascii_lowercase()));
        }
        assert!(
            PROGRAM_EXTENSIONS
                .iter()
                .all(|(_, reason)| reason.group() == Group::Program)
        );
        assert!(
            PROGRAM_TYPES
                .iter()
                .all(|(_, reason)| reason.group() == Group::Program)
        );
    }

    #[test]
    fn programs_are_known_by_their_extension() {
        for name in [
            "setup.exe",
            "run.sh",
            "launch.desktop",
            "profile.mobileconfig",
            "x.msc",
            "SETUP.EXE",
        ] {
            assert_eq!(by_name(name, "").group, Group::Program, "{name}");
        }
        assert_eq!(by_name("setup.exe", "").reason, Reason::WindowsProgram);
        assert_eq!(by_name("run.sh", "").reason, Reason::Script);
        assert_eq!(by_name("launch.desktop", "").reason, Reason::Launcher);
        assert_eq!(by_name("profile.mobileconfig", "").reason, Reason::Profile);
    }

    #[test]
    fn a_mime_type_more_dangerous_than_the_name_wins() {
        let verdict = by_name("invoice.pdf", "application/x-msdownload");
        assert_eq!(sorted(verdict), (Group::Program, Reason::WindowsProgram));
        assert_eq!(
            by_name("invoice.pdf", "Application/X-MSDownload; name=x").group,
            Group::Program
        );
        assert_eq!(
            by_name("setup.exe", "application/pdf").group,
            Group::Program
        );
    }

    #[test]
    fn hidden_characters_and_trailing_dots_do_not_hide_a_program() {
        assert_eq!(by_name("invoice\u{202E}fdp.exe", "").group, Group::Program);
        assert_eq!(by_name("report.exe. ", "").group, Group::Program);
        assert_eq!(by_name("report.e\u{200B}xe", "").group, Group::Program);
        assert_eq!(real_extension("report.exe. ").as_deref(), Some("exe"));
        assert_eq!(real_extension("README"), None);
    }

    #[test]
    fn extensions_fold_as_windows_compares_them() {
        for name in ["a.\u{17F}cr", "b.p\u{131}f", "invoice.vb\u{17F}"] {
            assert_eq!(by_name(name, "").group, Group::Program, "{name}");
        }
        assert_eq!(real_extension("a.\u{17F}cr").as_deref(), Some("scr"));
        assert!(misleading("invoice.vb\u{17F}"));
        assert!(misleading("photo.j\u{E9}pg"));
    }

    #[test]
    fn outlook_s_blocked_extensions_are_programs_and_linking_documents_are_risky() {
        for name in [
            "a.htc",
            "a.its",
            "a.mcf",
            "a.xnk",
            "a.udl",
            "a.cnt",
            "a.hpj",
            "a.grp",
            "a.pssc",
            "a.psdm1",
            "a.cdxml",
            "a.appcontent-ms",
            "a.asx",
            "a.mad",
            "a.maw",
            "a.prf",
            "a.osd",
            "a.fxp",
            "a.prg",
            "a.class",
            "a.jar",
            "a.bgi",
            "a.ops",
            "a.pcd",
            "a.plg",
            "a.webpnp",
            "a.pst",
            "a.asp",
            "a.aspx",
            "a.tmp",
            "a.accdb",
            "a.accde",
            "a.accda",
            "a.accdr",
            "a.accdt",
        ] {
            assert_eq!(by_name(name, "").group, Group::Program, "{name}");
        }
        for name in ["a.one", "a.iqy", "a.slk"] {
            assert_eq!(
                sorted(by_name(name, "")),
                (Group::Risky, Reason::Commands),
                "{name}"
            );
        }
    }

    #[test]
    fn a_name_that_hides_its_real_type_is_misleading() {
        assert!(misleading("invoice\u{202E}fdp.exe"));
        assert!(misleading("report.exe. "));
        assert!(misleading("invoice.pdf.exe"));
        assert!(misleading("invoice.pdf      .exe"));
        assert!(!misleading("report.final.pdf"));
        assert!(!misleading("setup.exe"));
        assert!(misleading("photo.JPG.scr"));
        assert!(misleading("notes.txt.js"));
        assert!(!misleading("jquery.min.js"));
        assert!(!misleading("setup.v2.exe"));
        assert!(!misleading("install.x64.msi"));
    }

    const WRITTEN_NAME_CASES: &[&str] = &[
        "run.bat\t",
        "invoice.js\u{A0}",
        "x.vbs\n",
        "y.hta\u{2028}",
        "z.cmd\u{3000}",
        "w.ps1\u{85}",
        "v.exe\r\n. \t",
        "x.exe:foo.pdf",
        "report.pdf:x.exe",
        "a<b>c\"d|e?f*g.scr",
        "line\u{1}feed\u{1f}.js",
        "invoice\u{202E}fdp.exe",
        "photo\u{202E}gpj.scr",
        "report.e\u{200B}xe",
        "CON",
        "nul.txt",
        "com1.tar.gz",
        "Aux .doc",
        "...",
        " . ",
        "\u{202E}",
        "report.exe. ",
        "report.pdf.exe. . ",
        "../setup.exe",
        "..\\..\\evil.bat",
        ".exe",
        "notes.\t\u{202E}",
        "letter.pdf",
        "COM0",
        "lpt0.txt",
    ];

    fn long_names() -> Vec<String> {
        vec![
            format!("{}.exe.pdf", "A".repeat(251)),
            format!("{}.exe", "\u{1F600}".repeat(100)),
            format!("{}.pdf", "\u{65E5}".repeat(120)),
            format!("{}.exe", "a".repeat(300)),
            format!("x.{}", "b".repeat(300)),
            format!("{}. . .", "c".repeat(300)),
        ]
    }

    #[test]
    fn the_name_judged_is_the_name_written() {
        let long = long_names();
        for name in WRITTEN_NAME_CASES
            .iter()
            .copied()
            .chain(long.iter().map(String::as_str))
        {
            let written = disk_name(name);
            assert_eq!(disk_name(&written), written, "{name:?}");
            for mime in ["", "application/pdf", "application/x-msdownload"] {
                assert_eq!(by_name(&written, mime), by_name(name, mime), "{name:?}");
            }
            assert_eq!(
                written
                    .rsplit_once('.')
                    .map(|(_, extension)| extension.to_lowercase()),
                real_extension(name),
                "{name:?} -> {written:?}"
            );
        }
        for name in ["run.bat\t", "invoice.js\u{A0}", "x.vbs\n", "y.hta\u{2028}"] {
            assert_eq!(by_name(name, "").group, Group::Program, "{name:?}");
        }
    }

    #[test]
    fn the_name_on_disk_is_a_safe_file_name() {
        assert_eq!(disk_name("invoice\u{202E}fdp.exe"), "invoicefdp.exe");
        assert_eq!(disk_name("report.pdf.exe. . "), "report.pdf.exe");
        assert_eq!(disk_name("../setup.exe"), "_setup.exe");
        assert_eq!(disk_name("../../.bashrc"), "_.._.bashrc");
        assert_eq!(disk_name("Grüße.pdf"), "Grüße.pdf");
        assert_eq!(disk_name("..."), "attachment");
        assert_eq!(disk_name("\u{202E}"), "attachment");
        assert_eq!(disk_name(" . "), "attachment");
        assert_eq!(disk_name("notes.\t\u{202E}"), "notes");
        assert_eq!(disk_name("x.exe:foo.pdf"), "x.exe_foo.pdf");
        assert_eq!(disk_name("next\u{85}line.txt"), "next_line.txt");
        assert_eq!(disk_name("run.bat\t"), "run.bat");
        for name in [
            "x.bat:notes.txt",
            "a<b>c\"d|e?f*g.scr",
            "line\u{1}feed\u{1f}.js",
        ] {
            let written = disk_name(name);
            assert!(
                !written
                    .chars()
                    .any(|c| ":<>\"|?*/\\".contains(c) || c.is_control()),
                "{name:?} -> {written:?}"
            );
        }
    }

    #[test]
    fn the_name_on_disk_fits_every_file_system() {
        for name in long_names() {
            let written = disk_name(&name);
            assert!(written.len() <= 255, "{written:?}");
            assert!(written.encode_utf16().count() <= 255, "{written:?}");
        }
        let written = disk_name(&format!("{}.exe.pdf", "A".repeat(251)));
        assert!(written.ends_with(".pdf"), "{written:?}");
        assert!(written.starts_with("AAAA"), "{written:?}");
        assert!(disk_name(&format!("{}.exe", "\u{1F600}".repeat(100))).ends_with(".exe"));
    }

    #[test]
    fn a_zip_entry_named_only_by_its_extension_is_judged_by_it() {
        for entry in [".exe", "docs/.lnk", ".hta", "docs\\.EXE"] {
            assert_eq!(
                listed("photos.zip", &[entry]).group,
                Group::Program,
                "{entry}"
            );
        }
        assert_eq!(
            sorted(listed(
                "letter.docx",
                &["[Content_Types].xml", "word/.docm"]
            )),
            (Group::Risky, Reason::Macros)
        );
    }

    #[test]
    fn files_mail_programs_block_are_programs() {
        for name in ["a.pst", "a.tmp", "a.pcd", "a.plg"] {
            assert_eq!(
                sorted(by_name(name, "")),
                (Group::Program, Reason::Blocked),
                "{name}"
            );
        }
        assert_eq!(
            sorted(by_name("a.ops", "")),
            (Group::Program, Reason::Profile)
        );
    }

    #[test]
    fn the_name_on_disk_is_never_a_windows_device() {
        assert_eq!(disk_name("COM0"), "_COM0");
        assert_eq!(disk_name("lpt0.txt"), "_lpt0.txt");
        assert_eq!(disk_name("CON"), "_CON");
        assert_eq!(disk_name("nul.txt"), "_nul.txt");
        assert_eq!(disk_name("com1.tar.gz"), "_com1.tar.gz");
        assert_eq!(disk_name("LPT\u{b9}.pdf"), "_LPT\u{b9}.pdf");
        assert_eq!(disk_name("Aux .doc"), "_Aux .doc");
        assert_eq!(disk_name("console.txt"), "console.txt");
        assert_eq!(disk_name("com10.txt"), "com10.txt");
        assert_eq!(disk_name("CONIN$"), "_CONIN$");
        assert_eq!(disk_name("conout$.txt"), "_conout$.txt");
    }

    #[test]
    fn a_name_that_hides_its_real_type_says_so() {
        assert_eq!(
            hidden_type("invoice.pdf.exe").as_deref(),
            Some("The name hides its real type: it ends in .exe.")
        );
        assert_eq!(
            hidden_type("report.pdf      .exe").as_deref(),
            Some("The name hides its real type: it ends in .exe.")
        );
        assert_eq!(
            hidden_type("invoice\u{202E}fdp.exe").as_deref(),
            Some("The name hides its real type: it ends in .exe.")
        );
        assert_eq!(
            hidden_type("run.bat\t").as_deref(),
            Some("The name hides its real type: it ends in .bat.")
        );
        assert_eq!(hidden_type("setup.exe"), None);
        assert_eq!(hidden_type("report.final.pdf"), None);
    }

    #[test]
    fn the_name_on_disk_drops_hidden_characters_and_the_name_on_screen_shows_them() {
        assert_eq!(disk_name("invoice\u{202E}fdp.exe"), "invoicefdp.exe");
        assert_eq!(disk_name("report.exe. "), "report.exe");
        assert_eq!(disk_name("letter.pdf"), "letter.pdf");
        assert!(shown_name("invoice\u{202E}fdp.exe").contains("<U+202E>"));
        assert_eq!(
            shown_name("invoice.pdf   .exe"),
            "invoice.pdf<U+0020><U+0020><U+0020>.exe"
        );
        assert_eq!(shown_name("report.exe. "), "report.exe.<U+0020>");
        assert_eq!(shown_name("my letter.pdf"), "my letter.pdf");
    }

    #[test]
    fn web_pages_are_known_by_their_extension() {
        for name in [
            "page.html",
            "notes.mht",
            "logo.svg",
            "logo.svgz",
            "page.xht",
        ] {
            assert_eq!(
                sorted(by_name(name, "")),
                (Group::WebPage, Reason::WebPage),
                "{name}"
            );
        }
        assert_eq!(by_name("x", "text/html").group, Group::WebPage);
    }

    #[test]
    fn macro_documents_archives_and_emails_are_risky() {
        for name in ["plan.docm", "old.doc", "sheet.fods"] {
            assert_eq!(sorted(by_name(name, "")), (Group::Risky, Reason::Macros));
        }
        for name in ["photos.zip", "box.slpc"] {
            assert_eq!(sorted(by_name(name, "")), (Group::Risky, Reason::Archive));
        }
        assert_eq!(
            sorted(by_name("fwd.eml", "")),
            (Group::Risky, Reason::Email)
        );
        assert_eq!(
            sorted(by_name("x", "message/rfc822")),
            (Group::Risky, Reason::Email)
        );
        assert_eq!(
            sorted(by_name("x.bin", "application/zip")),
            (Group::Risky, Reason::Archive)
        );
    }

    #[test]
    fn documents_are_ordinary_by_name() {
        for (name, mime) in [
            ("report.pdf", "application/pdf"),
            ("letter.docx", ""),
            ("letter.odt", ""),
        ] {
            assert_eq!(
                sorted(by_name(name, mime)),
                (Group::Ordinary, Reason::Ordinary)
            );
        }
    }

    #[test]
    fn first_bytes_raise_the_group() {
        let cases: [(&[u8], Group, Reason); 12] = [
            (b"\xCA\xFE\xBA\xBF\x00", Group::Program, Reason::MacProgram),
            (
                b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1\x00",
                Group::Risky,
                Reason::Macros,
            ),
            (b"MZ\x90\x00\x03", Group::Program, Reason::WindowsProgram),
            (b"\x7FELF\x02\x01", Group::Program, Reason::LinuxProgram),
            (b"\xCF\xFA\xED\xFE\x07", Group::Program, Reason::MacProgram),
            (b"#!/bin/sh\necho", Group::Program, Reason::Script),
            (b"[Desktop Entry]\nExec=x", Group::Program, Reason::Launcher),
            (
                b"\x4C\x00\x00\x00\x01\x14\x02\x00\x00",
                Group::Program,
                Reason::Shortcut,
            ),
            (b"<!DOCTYPE html><p>", Group::WebPage, Reason::WebPage),
            (b"  \n<HTML><body>", Group::WebPage, Reason::WebPage),
            (b"\xEF\xBB\xBF<html>", Group::WebPage, Reason::WebPage),
            (b"%PDF-1.7\n", Group::Ordinary, Reason::Ordinary),
        ];
        for (bytes, group, reason) in cases {
            assert_eq!(
                sorted(by_bytes("invoice.pdf", "application/pdf", bytes)),
                (group, reason),
                "{bytes:?}"
            );
        }
    }

    #[test]
    fn markup_in_any_file_s_first_bytes_is_a_web_page() {
        for bytes in [
            &b"<div onclick=x>Invoice</div>"[..],
            b"<TITLE>Invoice</TITLE>",
            b"\xEF\xBB\xBF \r\n<script>x()</script>",
            b"<a href=x>here</a>",
            b"<p>Hello",
            b"<!-- saved page -->",
            b"<iframe src=x>",
            b"<h1>Hi",
            b"<font size=2>",
            b"<table>",
            b"<style>",
            b"<body>",
            b"<br>",
            b"<head>",
        ] {
            for name in ["README", "notes.txt", "x"] {
                assert_eq!(
                    sorted(by_bytes(name, "", bytes)),
                    (Group::WebPage, Reason::WebPage),
                    "{name} {bytes:?}"
                );
            }
        }
        for bytes in [
            &b"<abbr>"[..],
            b"<?xml version=\"1.0\"?>",
            b"plain <p> text",
        ] {
            assert_eq!(
                sorted(by_bytes("notes.txt", "", bytes)),
                (Group::Ordinary, Reason::Ordinary),
                "{bytes:?}"
            );
        }
    }

    #[test]
    fn an_ole_file_is_a_legacy_office_document_unless_its_name_says_more() {
        let ole = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1\x00\x00";
        for name in ["letter.docx", "report.pdf"] {
            assert_eq!(
                sorted(by_bytes(name, "", ole)),
                (Group::Risky, Reason::Macros)
            );
        }
        assert_eq!(
            sorted(by_bytes("fwd.msg", "", ole)),
            (Group::Risky, Reason::Email)
        );
        assert_eq!(
            sorted(by_bytes("setup.msi", "", ole)),
            (Group::Program, Reason::Installer)
        );
    }

    #[test]
    fn bytes_never_lower_the_name_s_group() {
        assert_eq!(by_bytes("setup.exe", "", b"%PDF-1.7").group, Group::Program);
        assert_eq!(by_bytes("plan.docm", "", b"").group, Group::Risky);
    }

    #[test]
    fn a_zip_is_judged_by_its_listing() {
        assert_eq!(
            sorted(listed("invoice.pdf", &["a.txt"])),
            (Group::Risky, Reason::Archive)
        );
        let verdict = listed("photos.zip", &["photo.jpg", "setup.exe"]);
        assert_eq!(verdict.group, Group::Program);
        assert_eq!(verdict.inside.as_deref(), Some("setup.exe"));
        assert_eq!(verdict.text(), "This archive holds a program: setup.exe.");
        assert_eq!(
            listed("box.slpc", &["slipcase.flyleaf.toml", "run.js"]).group,
            Group::Program
        );
        let bundle = listed(
            "photos.zip",
            &["Viewer.app/", "Viewer.app/Contents/Info.plist"],
        );
        assert_eq!(bundle.group, Group::Program);
        assert_eq!(bundle.inside.as_deref(), Some("Viewer.app"));
        assert_eq!(
            sorted(listed("photos.zip", &["inner.zip"])),
            (Group::Risky, Reason::Archive)
        );
    }

    #[test]
    fn an_encrypted_entry_cannot_be_checked() {
        let bytes = zip(&[("a.txt", 0), ("b.txt", ENCRYPTED_FLAG)]);
        assert_eq!(
            sorted(by_bytes("data.bin", "", &bytes)),
            (Group::Risky, Reason::Encrypted)
        );
        assert_eq!(
            sorted(by_bytes("photos.zip", "", &bytes)),
            (Group::Risky, Reason::Encrypted)
        );
        let bytes = zip(&[("setup.exe", ENCRYPTED_FLAG)]);
        assert_eq!(by_bytes("photos.zip", "", &bytes).group, Group::Program);
    }

    #[test]
    fn office_documents_are_ordinary_unless_they_hold_macros() {
        let docx = ["[Content_Types].xml", "_rels/.rels", "word/document.xml"];
        assert_eq!(
            sorted(listed("letter.docx", &docx)),
            (Group::Ordinary, Reason::Ordinary)
        );
        let docm = [docx.as_slice(), &["word/vbaProject.bin"]].concat();
        assert_eq!(
            sorted(listed("letter.docx", &docm)),
            (Group::Risky, Reason::Macros)
        );
        assert_eq!(
            sorted(listed("plan.docm", &docm)),
            (Group::Risky, Reason::Macros)
        );
        assert_eq!(
            sorted(listed("letter.docx", &["word/document.xml"])),
            (Group::Risky, Reason::Archive)
        );
    }

    #[test]
    fn a_zip_with_bytes_in_front_is_judged_by_its_listing() {
        let docm = [
            ("[Content_Types].xml", 0),
            ("word/document.xml", 0),
            ("word/vbaProject.bin", 0),
        ];
        assert_eq!(
            sorted(by_bytes("letter.docx", "", &zip_after(b"junk", &docm))),
            (Group::Risky, Reason::Macros)
        );
        let odt = [
            ("mimetype", 0),
            ("content.xml", 0),
            ("Basic/Module1.xml", 0),
        ];
        assert_eq!(
            sorted(by_bytes("letter.odt", "", &zip_after(b"junk", &odt))),
            (Group::Risky, Reason::Macros)
        );
        let mut shifted = b"junk".to_vec();
        shifted.extend_from_slice(&zip(&docm));
        assert_eq!(
            sorted(by_bytes("letter.docx", "", &shifted)),
            (Group::Risky, Reason::Unlisted)
        );
        let mut program = b"MZ\x90\x00".to_vec();
        program.extend_from_slice(&zip(&[("a.txt", 0)]));
        assert_eq!(by_bytes("invoice.pdf", "", &program).group, Group::Program);
    }

    #[test]
    fn macros_are_found_under_either_separator() {
        for entry in [
            "word/vbaProject.bin",
            "word\\vbaProject.bin",
            "vbaProject.bin",
        ] {
            assert_eq!(
                sorted(listed("letter.docx", &["[Content_Types].xml", entry])),
                (Group::Risky, Reason::Macros),
                "{entry}"
            );
        }
        assert_eq!(
            sorted(listed(
                "letter.docx",
                &["[Content_Types].xml", "word\\notvbaProject.bin"]
            )),
            (Group::Ordinary, Reason::Ordinary)
        );
    }

    #[test]
    fn opendocument_files_are_ordinary_unless_they_hold_macros() {
        let odt = ["mimetype", "content.xml", "Pictures/logo.svg"];
        assert_eq!(
            sorted(listed("letter.odt", &odt)),
            (Group::Ordinary, Reason::Ordinary)
        );
        for macros in [
            "Basic/Standard/Module1.xml",
            "Basic\\Standard\\Module1.xml",
            "scripts/python/parcel.xml",
            "Scripts\\python\\parcel.xml",
        ] {
            let with_macros = [odt.as_slice(), &[macros]].concat();
            assert_eq!(
                sorted(listed("letter.odt", &with_macros)),
                (Group::Risky, Reason::Macros),
                "{macros}"
            );
        }
        assert_eq!(
            sorted(listed("letter.odt", &["content.xml", "styles.xml"])),
            (Group::Risky, Reason::Archive)
        );
    }

    #[test]
    fn entry_names_are_read_as_utf8_or_latin1() {
        let bytes = zip(&[("caf\u{e9}.txt", UTF8_FLAG)]);
        let entries = zip_entries(&bytes).unwrap();
        assert_eq!(entries[0].name, "caf\u{e9}.txt");
        assert!(!entries[0].encrypted);
        let mut bytes = zip(&[("cafX.txt", 0)]);
        let at = bytes.windows(8).rposition(|w| w == b"cafX.txt").unwrap();
        bytes[at + 3] = 0xE9;
        assert_eq!(zip_entries(&bytes).unwrap()[0].name, "caf\u{e9}.txt");
    }

    fn zip_with_extras(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut directory = Vec::new();
        for (name, extra) in entries {
            let offset = bytes.len() as u32;
            bytes.extend_from_slice(b"PK\x03\x04\x14\x00\x00\x00");
            bytes.extend_from_slice(&[0; 18]);
            bytes.extend_from_slice(&(name.len() as u16).to_le_bytes());
            bytes.extend_from_slice(&[0, 0]);
            bytes.extend_from_slice(name.as_bytes());
            directory.extend_from_slice(b"PK\x01\x02\x14\x00\x14\x00\x00\x00");
            directory.extend_from_slice(&[0; 18]);
            directory.extend_from_slice(&(name.len() as u16).to_le_bytes());
            directory.extend_from_slice(&(extra.len() as u16).to_le_bytes());
            directory.extend_from_slice(&[0; 10]);
            directory.extend_from_slice(&offset.to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
            directory.extend_from_slice(extra);
        }
        let start = bytes.len() as u32;
        bytes.extend_from_slice(&directory);
        bytes.extend_from_slice(&end_record(
            entries.len() as u16,
            directory.len() as u32,
            start,
        ));
        bytes
    }

    fn zip_with_unicode_path(name: &str, extra: &[u8]) -> Vec<u8> {
        zip_with_extras(&[(name, extra)])
    }

    fn unicode_path_field(version: u8, name: &str) -> Vec<u8> {
        let mut field = vec![0x75, 0x70];
        field.extend_from_slice(&(5 + name.len() as u16).to_le_bytes());
        field.push(version);
        field.extend_from_slice(&[0; 4]);
        field.extend_from_slice(name.as_bytes());
        field
    }

    #[test]
    fn an_entry_s_unicode_path_is_judged_too() {
        let padding = [0x0A, 0x00, 0x02, 0x00, 0x00, 0x00];
        let extra = [&padding[..], &unicode_path_field(1, "docs/photo.exe")].concat();
        let verdict = by_bytes(
            "photos.zip",
            "",
            &zip_with_unicode_path("photo.jpg", &extra),
        );
        assert_eq!(
            sorted(verdict.clone()),
            (Group::Program, Reason::WindowsProgram)
        );
        assert_eq!(verdict.inside.as_deref(), Some("docs/photo.exe"));
        let macros = unicode_path_field(1, "word/vbaProject.bin");
        let archive = unicode_path_field(1, "inner.zip");
        for (extra, reason) in [(&macros, Reason::Macros), (&archive, Reason::Archive)] {
            let bytes =
                zip_with_extras(&[("[Content_Types].xml", &[]), ("word/document.xml", extra)]);
            assert_eq!(
                sorted(by_bytes("letter.docx", "", &bytes)),
                (Group::Risky, reason)
            );
        }
        for extra in [
            unicode_path_field(2, "photo.exe"),
            unicode_path_field(1, "photo.exe")[..12].to_vec(),
            vec![0x75, 0x70, 0xFF, 0x00, 0x01],
        ] {
            let bytes = zip_with_unicode_path("photo.jpg", &extra);
            let entries = zip_entries(&bytes).expect("listed");
            assert_eq!(entries[0].unicode_name, None, "{extra:?}");
            assert_eq!(sorted(by_bytes("photos.zip", "", &bytes)).0, Group::Risky);
        }
        let long = "a".repeat(LONGEST_NAME + 1);
        unlisted(&zip_with_unicode_path(
            "photo.jpg",
            &unicode_path_field(1, &long),
        ));
    }

    fn unlisted(bytes: &[u8]) {
        assert!(zip_entries(bytes).is_err());
        assert_eq!(
            sorted(by_bytes("data.bin", "", bytes)),
            (Group::Risky, Reason::Unlisted)
        );
        assert_eq!(
            sorted(by_bytes("photos.zip", "application/zip", bytes)),
            (Group::Risky, Reason::Unlisted)
        );
    }

    #[test]
    fn a_hostile_zip_is_risky_and_unlisted() {
        let good = zip(&[("a.txt", 0)]);
        let end = good.len() - 22;
        let size = (end - 35) as u32;

        let mut many = good.clone();
        many[end + 8..end + 12].copy_from_slice(&[0x60, 0xEA, 0x60, 0xEA]);
        unlisted(&many);

        let mut long_name = good.clone();
        let record = end - (46 + 5);
        long_name[record + 28..record + 30].copy_from_slice(&[0xFF, 0xFF]);
        unlisted(&long_name);

        let mut past_end = good[..end].to_vec();
        past_end.extend_from_slice(&end_record(1, size, 0x7FFF_FFF0));
        unlisted(&past_end);

        let mut zip64 = good[..end].to_vec();
        zip64.extend_from_slice(&end_record(0xFFFF, 0xFFFF_FFFF, 0xFFFF_FFFF));
        unlisted(&zip64);

        let mut locator = good[..end].to_vec();
        locator.extend_from_slice(b"PK\x06\x07");
        locator.extend_from_slice(&[0; 16]);
        locator.extend_from_slice(&end_record(1, size, (end - 51) as u32));
        unlisted(&locator);

        unlisted(&good[..good.len() - 5]);
        unlisted(&good[..end + 4]);
        unlisted(b"PK\x03\x04");

        let mut padded = vec![0u8; 200_000];
        padded[..4].copy_from_slice(b"PK\x03\x04");
        unlisted(&padded);
    }

    #[test]
    fn a_name_over_the_limit_is_unlisted() {
        let name = format!("{}.txt", "a".repeat(1_021));
        assert_eq!(name.len(), 1_025);
        unlisted(&zip(&[(&name, 0)]));
        let name = format!("{}.txt", "a".repeat(1_020));
        assert!(zip_entries(&zip(&[(&name, 0)])).is_ok());
    }

    #[test]
    fn eleven_thousand_entries_are_too_many() {
        let names: Vec<String> = (0..11_000).map(|n| format!("{n}.txt")).collect();
        let entries: Vec<(&str, u16)> = names.iter().map(|name| (name.as_str(), 0)).collect();
        unlisted(&zip(&entries));
    }
}
