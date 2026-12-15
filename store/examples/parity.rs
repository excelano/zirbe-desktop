// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use icu_normalizer::uts46::Uts46MapperBorrowed;
use icu_properties::props::{BidiClass, GeneralCategory, JoiningType};
use icu_properties::{CodePointMapData, PropertyNamesShort};
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::canonical_combining_class;
use unicode_security::mixed_script::AugmentedScriptSet;
use unicode_security::{MixedScript, skeleton};
use url::form_urlencoded::byte_serialize;
use zirbe_store::parity::{
    ARCHIVE_EXTENSIONS, ARCHIVE_TYPES, BUTTON_PADDING, BYTE_ORDER_MARK, COMMAND_EXTENSIONS,
    COMPOUND_FILE, CONTENT_TYPES, DESKTOP_ENTRY, DEVICE_NUMBERS, DEVICES, EMAIL_EXTENSIONS,
    EMAIL_TYPES, EMPTY_NAME, END_SEARCH, ENTITIES, FIRST_TRAINING, FORMAT, FORWARD, FREE_MAIL,
    Folded, HIDDEN_DECLARATIONS, HIDDEN_EXTENSION, HIDDEN_TYPE, HTML_STARTS, JUNK_THRESHOLD,
    LAYOUT_WIDTHS, LONG_PREFIX_CHARS, LONGEST_FILE_NAME, LONGEST_NAME, List, MACRO_EXTENSIONS,
    MARKUP_CAP, MIMETYPE, MIN_STRENGTH, MIN_TRAINED, MOST_ENTRIES, MOST_TOKENS, NUMBERED_DEVICES,
    ODF_MACRO_FOLDERS, PROGRAM_EXTENSIONS, PROGRAM_INSIDE, PROGRAM_TYPES, QUOTE_STARTS, REPLY,
    RESERVED, SAFE_LINKS, SETTLED, SHORTEST_EDITED, SIGNATURES, SIZE_PROPERTIES, SMTP_PROTOCOLS,
    SPAM_SCORE_HIGH, STRENGTH, TEXT_CAP, TRACKING_PARAMETERS, TRAILING_PUNCTUATION,
    TRUSTED_EXTENSIONS, UNKNOWN, UNWRAPPED_LEVELS, VBA_PROJECT, VOID_ELEMENTS, WEB_EXTENSIONS,
    WEB_TYPES, WORD_LENGTHS, WORDPRESS_FOLDERS, ZIP_STARTS, brand_names, designed, host_of,
    invisible, is_public_suffix, is_reply, list_title, mixed_script, one_edit, receipt,
};
use zirbe_store::{
    Account, BRANDS, Broad, CLICK_TRACKERS, Class, Facts, Filter, Group, Judge, Link, LinkWarning,
    Message, Reason, Receipt, Recipient, SHARED_HOSTS, Sites, Targets, Tracker, Warning,
    address_domain, approvable_site, brand_named, by_bytes, by_name, by_url, declared, destination,
    disk_name, filter_text, hidden_type, home, is_click_tracker, is_shared_host, judge, misleading,
    name_warnings, names_site, real_extension, registrable, shown_address, shown_host, shown_name,
    site_matches, spam_facts, subject_of, thread, tokens, too_broad_sender, too_broad_site,
    tracker_hosts, visible, warnings,
};

const ME: &str = "me@example.org";
const HIDDEN: [char; 5] = ['\u{00AD}', '\u{200B}', '\u{2060}', '\u{FEFF}', '\u{200E}'];

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let written = match arguments[..] {
        ["tables", dir] => write_tables(Path::new(dir)),
        ["vectors", file] => std::fs::write(file, vectors()),
        _ => {
            eprintln!("usage: parity tables <dir> | parity vectors <file>");
            std::process::exit(2);
        }
    };
    if let Err(error) = written {
        eprintln!("parity: {error}");
        std::process::exit(1);
    }
}

fn write_tables(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, text) in tables() {
        std::fs::write(dir.join(name), text)?;
    }
    Ok(())
}

const GENERATOR: &str = "zirbe-desktop's parity example";

fn unicode_version() -> String {
    let (major, minor, patch) = unicode_security::UNICODE_VERSION;
    let (rust_major, rust_minor, rust_patch) = char::UNICODE_VERSION;
    assert_eq!(
        (major, minor, patch),
        (rust_major.into(), rust_minor.into(), rust_patch.into()),
        "the standard library's letters and spaces follow another Unicode version than the skeletons and scripts"
    );
    let (normal_major, normal_minor, normal_patch) = unicode_normalization::UNICODE_VERSION;
    assert_eq!(
        (major, minor, patch),
        (
            normal_major.into(),
            normal_minor.into(),
            normal_patch.into()
        ),
        "normalization follows another Unicode version than the skeletons and scripts"
    );
    format!("{major}.{minor}.{patch}")
}

const IDNA_UNICODE_VERSION: &str = "17.0.0";

fn idna_unicode_version() -> &'static str {
    let category = CodePointMapData::<GeneralCategory>::new();
    let assigned = |code: u32| {
        char::from_u32(code).is_some_and(|c| category.get(c) != GeneralCategory::Unassigned)
    };
    assert!(
        assigned(0x10940) && assigned(0x323B0),
        "the idna crate's data lacks Sidetic and CJK Extension J, new in Unicode 17.0.0"
    );
    assert!(
        !assigned(0x0558) && !assigned(0x3D000),
        "the idna crate's data holds scalars new in Unicode 18.0.0; name its version in IDNA_UNICODE_VERSION"
    );
    IDNA_UNICODE_VERSION
}

fn tables() -> Vec<(&'static str, String)> {
    vec![
        ("Tables.swift", rule_tables()),
        ("UnicodeData.swift", unicode_tables()),
        ("IDNAData.swift", idna_tables()),
    ]
}

fn swift_file(name: &str, members: &[String]) -> String {
    swift_file_from(
        &format!("Unicode {} data", unicode_version()),
        name,
        members,
    )
}

fn swift_file_from(source: &str, name: &str, members: &[String]) -> String {
    let mut text = format!(
        "// Author: David M. Anderson\n// Built with AI assistance (Claude, Anthropic)\n// Written by {GENERATOR} with {source}; rerun it instead of editing.\n\nenum {name} {{\n"
    );
    text += &members.join("\n");
    text += "}\n";
    text
}

fn constant(name: &str, value: impl std::fmt::Display) -> String {
    format!("    static let {name} = {value}\n")
}

fn string(name: &str, value: &str) -> String {
    constant(name, format!("\"{}\"", escaped(value)))
}

fn lines(name: &str, lines: impl IntoIterator<Item = String>) -> String {
    let mut text = format!("    static let {name} = \"\"\"\n");
    for line in lines {
        let kept = line.trim_end_matches(' ');
        text += "    ";
        text += &escaped(kept);
        text += &"\\u{20}".repeat(line.len() - kept.len());
        text += "\n";
    }
    text += "    \"\"\"\n";
    text
}

fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn owned(table: &[&str]) -> Vec<String> {
    table.iter().map(|entry| entry.to_string()).collect()
}

fn rule_tables() -> String {
    let brands = BRANDS.iter().map(|brand| {
        assert!(brand.names.iter().all(|name| !name.contains(['|', ';'])));
        assert!(
            brand
                .domains
                .iter()
                .all(|domain| !domain.contains(['|', ' ']))
        );
        format!("{}|{}", brand.names.join(";"), brand.domains.join(" "))
    });
    let reasons = [
        Broad::PublicSuffix,
        Broad::FreeMail,
        Broad::SharedHost,
        Broad::SharedPart,
        Broad::Forwarder,
    ]
    .map(|broad| string(reason_name(broad), broad.reason()));
    let tables = [
        constant("shortestEdited", SHORTEST_EDITED),
        constant("unwrappedLevels", UNWRAPPED_LEVELS),
        string("safeLinks", SAFE_LINKS),
        lines("brands", brands),
        lines("freeMail", owned(FREE_MAIL)),
        lines("sharedHosts", owned(SHARED_HOSTS)),
        lines("clickTrackers", owned(CLICK_TRACKERS)),
        lines("trackerHosts", owned(tracker_hosts())),
        lines("trackerSizeProperties", owned(&SIZE_PROPERTIES)),
        lines(
            "trackerHiddenDeclarations",
            HIDDEN_DECLARATIONS
                .iter()
                .map(|(property, value)| format!("{property}|{value}")),
        ),
        lines(
            "smtpProtocols",
            SMTP_PROTOCOLS
                .iter()
                .map(|(protocol, authenticated)| format!("{protocol}|{authenticated}")),
        ),
        lines("trackingParameters", owned(TRACKING_PARAMETERS)),
        lines("wordpressFolders", owned(WORDPRESS_FOLDERS)),
        lines(
            "formatRanges",
            FORMAT
                .iter()
                .map(|(first, last)| format!("{first:04X} {last:04X}")),
        ),
        lines("replyPrefixes", owned(REPLY)),
        lines("forwardPrefixes", owned(FORWARD)),
        constant("attachmentMostEntries", MOST_ENTRIES),
        constant("attachmentLongestName", LONGEST_NAME),
        constant("attachmentLongestFileName", LONGEST_FILE_NAME),
        string("attachmentEmptyName", EMPTY_NAME),
        string("attachmentReserved", RESERVED),
        lines("attachmentDevices", owned(DEVICES)),
        lines("attachmentNumberedDevices", owned(NUMBERED_DEVICES)),
        lines("attachmentDeviceNumbers", owned(DEVICE_NUMBERS)),
        string("attachmentProgramInside", PROGRAM_INSIDE),
        string("attachmentHiddenType", HIDDEN_TYPE),
        string("attachmentHiddenExtension", HIDDEN_EXTENSION),
        constant("attachmentEndSearch", END_SEARCH),
        string("attachmentCompoundFile", &hex_bytes(COMPOUND_FILE)),
        lines("attachmentSignatures", signature_lines()),
        lines(
            "attachmentZipStarts",
            ZIP_STARTS.iter().map(|start| hex_bytes(start)),
        ),
        string("attachmentByteOrderMark", &hex_bytes(BYTE_ORDER_MARK)),
        string(
            "attachmentDesktopEntry",
            &String::from_utf8_lossy(DESKTOP_ENTRY),
        ),
        lines(
            "attachmentHtmlStarts",
            HTML_STARTS
                .iter()
                .map(|start| String::from_utf8_lossy(start).into_owned()),
        ),
        string("attachmentContentTypes", CONTENT_TYPES),
        string("attachmentMimetype", MIMETYPE),
        string("attachmentVbaProject", VBA_PROJECT),
        lines("attachmentOdfMacroFolders", owned(ODF_MACRO_FOLDERS)),
        lines("attachmentReasonTexts", reason_text_lines()),
        lines("attachmentReasonGroups", reason_group_lines()),
        lines("attachmentProgramExtensions", reasoned(PROGRAM_EXTENSIONS)),
        lines("attachmentWebExtensions", owned(WEB_EXTENSIONS)),
        lines("attachmentMacroExtensions", owned(MACRO_EXTENSIONS)),
        lines("attachmentCommandExtensions", owned(COMMAND_EXTENSIONS)),
        lines("attachmentArchiveExtensions", owned(ARCHIVE_EXTENSIONS)),
        lines("attachmentEmailExtensions", owned(EMAIL_EXTENSIONS)),
        lines("attachmentTrustedExtensions", owned(TRUSTED_EXTENSIONS)),
        lines("attachmentProgramTypes", reasoned(PROGRAM_TYPES)),
        lines("attachmentWebTypes", owned(WEB_TYPES)),
        lines("attachmentArchiveTypes", owned(ARCHIVE_TYPES)),
        lines("attachmentEmailTypes", owned(EMAIL_TYPES)),
        constant("designLayoutFirst", LAYOUT_WIDTHS.start),
        constant("designLayoutEnd", LAYOUT_WIDTHS.end),
        constant("designButtonPadding", BUTTON_PADDING),
        lines("designQuoteStarts", owned(&QUOTE_STARTS)),
        constant("junkTextCap", TEXT_CAP),
        constant("junkMarkupCap", MARKUP_CAP),
        lines("junkVoidElements", owned(VOID_ELEMENTS)),
        constant("junkShortestWord", WORD_LENGTHS.start()),
        constant("junkLongestWord", WORD_LENGTHS.end()),
        constant("junkLongPrefixChars", LONG_PREFIX_CHARS),
        string(
            "junkTrailingPunctuation",
            &TRAILING_PUNCTUATION.iter().collect::<String>(),
        ),
        constant("junkSpamScoreHigh", format!("{SPAM_SCORE_HIGH:?}")),
        constant("junkThreshold", format!("{JUNK_THRESHOLD:?}")),
        constant("junkMinTrained", MIN_TRAINED),
        constant("junkMostTokens", MOST_TOKENS),
        constant("junkMinStrength", format!("{MIN_STRENGTH:?}")),
        constant("junkStrength", format!("{STRENGTH:?}")),
        constant("junkUnknown", format!("{UNKNOWN:?}")),
        constant("junkFirstTraining", FIRST_TRAINING),
        constant("junkSettledSeconds", SETTLED.num_seconds()),
        lines("junkEntities", junk_table_lines()),
    ];
    swift_file("GeneratedTables", &[&tables[..], &reasons[..]].concat())
}

macro_rules! reasons {
    ($($variant:ident),* $(,)?) => {
        const REASONS: &[Reason] = &[$(Reason::$variant),*];

        fn attachment_reason(reason: Reason) -> String {
            match reason {
                $(Reason::$variant => lower_camel(stringify!($variant).to_string()),)*
            }
        }
    };
}

reasons!(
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
);

fn lower_camel(name: String) -> String {
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_lowercase().chain(chars).collect())
        .unwrap_or_default()
}

fn attachment_group(group: Group) -> String {
    group.name().to_string()
}

fn hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

fn reasoned(table: &[(&str, Reason)]) -> Vec<String> {
    table
        .iter()
        .map(|(key, reason)| {
            assert!(!key.contains('|'));
            format!("{key}|{}", attachment_reason(*reason))
        })
        .collect()
}

fn signature_lines() -> Vec<String> {
    SIGNATURES
        .iter()
        .map(|(start, reason)| format!("{}|{}", hex_bytes(start), attachment_reason(*reason)))
        .collect()
}

fn reason_group_lines() -> Vec<String> {
    REASONS
        .iter()
        .map(|reason| {
            format!(
                "{}|{}",
                attachment_reason(*reason),
                attachment_group(reason.group())
            )
        })
        .collect()
}

fn reason_text_lines() -> Vec<String> {
    REASONS
        .iter()
        .map(|reason| format!("{}|{}", attachment_reason(*reason), reason.text()))
        .collect()
}

fn reason_name(broad: Broad) -> &'static str {
    match broad {
        Broad::PublicSuffix => "publicSuffixReason",
        Broad::FreeMail => "freeMailReason",
        Broad::SharedHost => "sharedHostReason",
        Broad::SharedPart => "sharedPartReason",
        Broad::Forwarder => "forwarderReason",
    }
}

fn unicode_tables() -> String {
    let mut skeletons = Vec::new();
    let mut ignorable: Vec<(u32, u32, String)> = Vec::new();
    let mut scripts: Vec<(u32, u32, String)> = Vec::new();
    let mut alphanumeric: Vec<(u32, u32, String)> = Vec::new();
    let mut whitespace: Vec<(u32, u32, String)> = Vec::new();
    let mut decompositions = Vec::new();
    let mut compatibility = Vec::new();
    let mut combining: Vec<(u32, u32, String)> = Vec::new();
    let mut lowercase = Vec::new();
    let mut extension_fold = Vec::new();
    let mut ignorable_in_case: Vec<(u32, u32, String)> = Vec::new();
    let mut cased: Vec<(u32, u32, String)> = Vec::new();
    for c in (0..=0x10FFFF).filter_map(char::from_u32) {
        let code = c as u32;
        let alone = c.to_string();
        if alone.nfd().eq([c]) {
            let shape: Vec<char> = skeleton(&alone).collect();
            if shape.is_empty() {
                extend(&mut ignorable, code, String::new());
            } else if shape != [c] {
                skeletons.push(format!("{code:04X} {}", hex(&shape)));
            }
        }
        let set = AugmentedScriptSet::for_char(c);
        if !set.is_all() {
            extend(&mut scripts, code, script_names(set).join(" "));
        }
        if c.is_alphanumeric() {
            extend(&mut alphanumeric, code, String::new());
        }
        if c.is_whitespace() {
            extend(&mut whitespace, code, String::new());
        }
        if !is_hangul_syllable(c) {
            let canonical: Vec<char> = alone.nfd().collect();
            if canonical != [c] {
                decompositions.push(format!("{code:04X} {}", hex(&canonical)));
            }
            let compatible: Vec<char> = alone.nfkd().collect();
            if compatible != canonical {
                compatibility.push(format!("{code:04X} {}", hex(&compatible)));
            }
        }
        let class = canonical_combining_class(c);
        if class != 0 {
            extend(&mut combining, code, class.to_string());
        }
        let lower: Vec<char> = c.to_lowercase().collect();
        if lower != [c] {
            lowercase.push(format!("{code:04X} {}", hex(&lower)));
        }
        let fold: Vec<char> = c.to_uppercase().flat_map(char::to_lowercase).collect();
        if fold != lower {
            extension_fold.push(format!("{code:04X} {}", hex(&fold)));
        }
        let classes = case_classes(c);
        if classes.ignorable {
            extend(&mut ignorable_in_case, code, String::new());
        }
        if classes.cased {
            extend(&mut cased, code, String::new());
        }
    }
    let compositions = compositions().into_iter().map(|(a, b, c)| hex(&[a, b, c]));
    swift_file(
        "GeneratedUnicode",
        &[
            string("version", &unicode_version()),
            lines("skeletons", skeletons),
            lines("ignorable", ranges(ignorable)),
            lines("scripts", ranges(scripts)),
            lines("alphanumeric", ranges(alphanumeric)),
            lines("whitespace", ranges(whitespace)),
            lines("decompositions", decompositions),
            lines("compatibility", compatibility),
            lines("combiningClasses", ranges(combining)),
            lines("compositions", compositions),
            lines("lowercase", lowercase),
            lines("extensionFold", extension_fold),
            lines("caseIgnorable", ranges(ignorable_in_case)),
            lines("cased", ranges(cased)),
        ],
    )
}

fn idna_tables() -> String {
    let bidi = CodePointMapData::<BidiClass>::new();
    let bidi_names = PropertyNamesShort::<BidiClass>::new();
    let joining = CodePointMapData::<JoiningType>::new();
    let joining_names = PropertyNamesShort::<JoiningType>::new();
    let category = CodePointMapData::<GeneralCategory>::new();
    let mut valid: Vec<(u32, u32, String)> = Vec::new();
    let mut ignored: Vec<(u32, u32, String)> = Vec::new();
    let mut mapped = Vec::new();
    let mut classes: Vec<(u32, u32, String)> = Vec::new();
    let mut joins: Vec<(u32, u32, String)> = Vec::new();
    let mut marks: Vec<(u32, u32, String)> = Vec::new();
    for c in (0..=0x10FFFF).filter_map(char::from_u32) {
        let code = c as u32;
        match idna_mapping(c) {
            Idna::Valid => extend(&mut valid, code, String::new()),
            Idna::Ignored => extend(&mut ignored, code, String::new()),
            Idna::Mapped(to) => mapped.push(format!("{code:04X} {}", hex(&to))),
            Idna::Disallowed => {}
        }
        let class = bidi.get(c);
        if class != BidiClass::LeftToRight {
            let name = bidi_names.get(class).expect("a bidi class name");
            extend(&mut classes, code, name.to_string());
        }
        let join = joining.get(c);
        if [
            JoiningType::DualJoining,
            JoiningType::LeftJoining,
            JoiningType::RightJoining,
            JoiningType::Transparent,
            JoiningType::JoinCausing,
        ]
        .contains(&join)
        {
            let name = joining_names.get(join).expect("a joining type name");
            extend(&mut joins, code, name.to_string());
        }
        if [
            GeneralCategory::NonspacingMark,
            GeneralCategory::SpacingMark,
            GeneralCategory::EnclosingMark,
        ]
        .contains(&category.get(c))
        {
            extend(&mut marks, code, String::new());
        }
    }
    swift_file_from(
        &format!(
            "the idna crate's Unicode {} UTS 46 data",
            idna_unicode_version()
        ),
        "GeneratedIDNA",
        &[
            string("version", idna_unicode_version()),
            lines("valid", ranges(valid)),
            lines("ignored", ranges(ignored)),
            lines("mapped", mapped),
            lines("bidiClasses", ranges(classes)),
            lines("joiningTypes", ranges(joins)),
            lines("marks", ranges(marks)),
        ],
    )
}

enum Idna {
    Valid,
    Ignored,
    Mapped(Vec<char>),
    Disallowed,
}

fn idna_mapping(c: char) -> Idna {
    let to: Vec<char> = Uts46MapperBorrowed::new()
        .map_normalize(std::iter::once(c))
        .collect();
    if to.is_empty() {
        Idna::Ignored
    } else if to == ['\u{FFFD}'] {
        Idna::Disallowed
    } else if to == [c] {
        Idna::Valid
    } else {
        Idna::Mapped(to)
    }
}

fn ranges(ranges: Vec<(u32, u32, String)>) -> impl Iterator<Item = String> {
    ranges.into_iter().map(|(first, last, names)| {
        format!("{first:04X} {last:04X} {names}")
            .trim_end()
            .to_string()
    })
}

fn is_hangul_syllable(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

fn compositions() -> Vec<(char, char, char)> {
    let mut by_nfd: HashMap<String, Vec<char>> = HashMap::new();
    for c in (0..=0x10FFFF).filter_map(char::from_u32) {
        by_nfd
            .entry(c.to_string().nfd().collect())
            .or_default()
            .push(c);
    }
    let mut found = Vec::new();
    for c in (0..=0x10FFFF).filter_map(char::from_u32) {
        let parts: Vec<char> = c.to_string().nfd().collect();
        if parts.len() < 2 || is_hangul_syllable(c) {
            continue;
        }
        for at in 1..parts.len() {
            let firsts = by_nfd.get(&parts[..at].iter().collect::<String>());
            let seconds = by_nfd.get(&parts[at..].iter().collect::<String>());
            for (&a, &b) in firsts
                .into_iter()
                .flatten()
                .flat_map(|a| seconds.into_iter().flatten().map(move |b| (a, b)))
            {
                if unicode_normalization::char::compose(a, b) == Some(c) {
                    found.push((a, b, c));
                }
            }
        }
    }
    found
}

struct CaseClasses {
    ignorable: bool,
    cased: bool,
}

fn case_classes(c: char) -> CaseClasses {
    let final_sigma = |text: String, at: usize| text.to_lowercase().chars().nth(at) == Some('ς');
    let after = final_sigma(format!("AΣ{c}"), 1);
    let lowered = format!("A{c}Σ").to_lowercase();
    let before = lowered.ends_with('ς');
    let ignorable = after && before;
    CaseClasses {
        ignorable,
        cased: !ignorable && before,
    }
}

fn changes(c: char) -> bool {
    let alone = c.to_string();
    !alone.nfd().eq([c]) || !alone.nfkc().eq([c]) || !c.to_lowercase().eq([c])
}

fn table_scalars() -> Vec<char> {
    (0..=0x10FFFF)
        .filter_map(char::from_u32)
        .filter(|c| !is_hangul_syllable(*c))
        .filter(|c| {
            let classes = case_classes(*c);
            changes(*c) || canonical_combining_class(*c) != 0 || classes.ignorable || classes.cased
        })
        .collect()
}

fn extend(ranges: &mut Vec<(u32, u32, String)>, code: u32, value: String) {
    match ranges.last_mut() {
        Some((_, last, held)) if *last + 1 == code && *held == value => *last = code,
        _ => ranges.push((code, code, value)),
    }
}

fn hex(text: &[char]) -> String {
    text.iter()
        .map(|c| format!("{:04X}", *c as u32))
        .collect::<Vec<_>>()
        .join(" ")
}

fn script_names(set: AugmentedScriptSet) -> Vec<&'static str> {
    if set.is_empty() {
        return Vec::new();
    }
    if set.is_all() {
        return vec!["All"];
    }
    [(set.hanb, "Hanb"), (set.jpan, "Jpan"), (set.kore, "Kore")]
        .into_iter()
        .filter_map(|(held, name)| held.then_some(name))
        .chain(set.base.iter().map(|script| script.short_name()))
        .collect()
}

fn vectors() -> String {
    let mut cases = BTreeMap::new();
    cases.insert("generator", json!(GENERATOR));
    cases.insert("unicode", json!(unicode_version()));
    cases.insert("idna_unicode", json!(idna_unicode_version()));
    cases.insert("target_sets", target_sets_json());
    cases.insert("hosts", hosts());
    cases.insert("addresses", addresses());
    cases.insert("texts", texts());
    cases.insert("normalization", normalization());
    cases.insert("one_edit", one_edits());
    cases.insert("look_alike", look_alikes());
    cases.insert("name_warnings", name_warning_cases());
    cases.insert("sender_warnings", sender_warnings());
    cases.insert("sites", site_cases());
    cases.insert("site_matches", site_match_cases());
    cases.insert("url_hosts", url_hosts());
    cases.insert("links", link_cases());
    cases.insert("names_site", names_site_cases());
    cases.insert("link_warning_texts", link_warning_texts());
    cases.insert("warning_texts", warning_texts());
    cases.insert("broad_reasons", broad_reasons());
    cases.insert("subjects", subjects());
    cases.insert("list_titles", list_titles());
    cases.insert("list_conversations", list_conversations());
    cases.insert("attachments_by_name", attachments_by_name());
    cases.insert("attachments_by_bytes", attachments_by_bytes());
    cases.insert("trackers_declared", trackers_declared());
    cases.insert("trackers_by_url", trackers_by_url());
    cases.insert("design", design_cases());
    cases.insert("junk_text", junk_text());
    cases.insert("receipts", receipts());
    cases.insert("homes", homes_json());
    cases.insert("junk_tokens", junk_tokens_json());
    cases.insert("junk_spam_facts", junk_spam_facts());
    cases.insert("junk_training", junk_training_json());
    cases.insert("junk_scores", junk_scores());
    let fields: Vec<String> = cases
        .iter()
        .map(|(key, value)| format!("{}: {}", compact(&json!(key)), one_case_a_line(value)))
        .collect();
    format!("{{\n{}\n}}\n", fields.join(",\n"))
}

fn tracker_name(found: Option<Tracker>) -> Value {
    match found {
        Some(Tracker::Size) => json!("size"),
        Some(Tracker::Hidden) => json!("hidden"),
        Some(Tracker::Host) => json!("host"),
        Some(Tracker::Recipient) => json!("recipient"),
        None => Value::Null,
    }
}

fn trackers_declared() -> Value {
    type Declared<'a> = (Option<&'a str>, Option<&'a str>, Option<&'a str>, bool);
    let cases: [Declared; 44] = [
        (Some("1"), Some("1"), None, false),
        (Some("1"), None, None, false),
        (None, Some("1"), None, false),
        (Some("600"), Some("1"), None, false),
        (Some("1"), Some("600"), None, false),
        (Some("0"), Some("0"), None, false),
        (Some("0px"), None, None, false),
        (Some("1px"), Some("1px"), None, false),
        (Some(" 1 "), None, None, false),
        (Some("1PX"), None, None, false),
        (Some("0.5"), None, None, false),
        (Some("1.0"), None, None, false),
        (Some("1.01"), None, None, false),
        (Some("2"), Some("2"), None, false),
        (Some("600"), Some("2"), None, false),
        (Some("100%"), Some("auto"), None, false),
        (Some("1%"), None, None, false),
        (Some("1em"), None, None, false),
        (Some("-1"), None, None, false),
        (Some(""), Some(""), None, false),
        (None, None, Some("width:1px;height:1px"), false),
        (None, None, Some("width: 1px; height:1px"), false),
        (None, None, Some("WIDTH:0"), false),
        (None, None, Some("max-width:1px"), false),
        (None, None, Some("max-height: 0 !important"), false),
        (None, None, Some("MAX-HEIGHT: 0 !important"), false),
        (None, None, Some("height: 1px ! important"), false),
        (None, None, Some("width: 10px; line-height: 1px"), false),
        (None, None, Some("min-width:1px"), false),
        (None, None, Some("width"), false),
        (None, None, Some("display:none"), false),
        (None, None, Some("display: NONE"), false),
        (None, None, Some("display:none !  IMPORTANT"), false),
        (None, None, Some("display:block"), false),
        (None, None, Some("visibility:hidden"), false),
        (None, None, Some("visibility:visible"), false),
        (None, None, Some("opacity:0"), false),
        (None, None, Some("opacity:0.0"), false),
        (None, None, Some("opacity: 0%"), false),
        (None, None, Some("opacity: 0.5"), false),
        (None, None, Some("color:red; opacity:0"), false),
        (None, None, None, true),
        (Some("600"), None, Some("display:none"), false),
        (Some("1"), None, Some("display:none"), true),
    ];
    cases
        .iter()
        .map(|(width, height, style, hidden)| {
            json!({
                "width": width,
                "height": height,
                "style": style,
                "hidden": hidden,
                "tracker": tracker_name(declared(*width, *height, *style, *hidden)),
            })
        })
        .collect()
}

fn trackers_by_url() -> Value {
    const ADDRESS: &str = "someone@example.com";
    let md5 = md5_hex(ADDRESS);
    let sha = sha256_hex(ADDRESS);
    let standard = STANDARD.encode(ADDRESS);
    let url_safe = standard.replace('+', "-").replace('/', "_");
    let shifted = |address: &str, prefix: usize| {
        let mut bytes = vec![0; prefix];
        bytes.extend_from_slice(address.as_bytes());
        let encoded = STANDARD_NO_PAD.encode(&bytes);
        encoded[(prefix * 8).div_ceil(6)..bytes.len() * 8 / 6].to_string()
    };
    const SYMBOLS: &str = "someone>x@example.com";
    let symbols = shifted(SYMBOLS, 1);
    assert!(symbols.contains('+'));
    const HOST: &str = "list-manage.com";
    assert!(tracker_hosts().contains(&HOST));
    let host = HOST;
    let urls: Vec<(String, Vec<&str>)> = vec![
        ("https://example.com/logo.png".into(), vec![ADDRESS]),
        ("https://example.com/logo.png".into(), vec![]),
        (format!("https://{host}/o.gif"), vec![]),
        (format!("https://{host}/o.gif"), vec![ADDRESS]),
        (format!("https://img.{host}/o.gif"), vec![]),
        (format!("https://{}/o.gif", host.to_uppercase()), vec![]),
        (format!("https://{host}./o.gif"), vec![]),
        (format!("http://{host}/o.gif"), vec![]),
        (format!("https://not{host}/o.gif"), vec![]),
        (format!("https://{host}.example.com/o.gif"), vec![]),
        (format!("ftp://{host}/o.gif"), vec![]),
        (format!("cid:open@{host}"), vec![]),
        (format!("https://example.com/redirect?to={host}"), vec![]),
        ("not a url".into(), vec![ADDRESS]),
        ("mailto:someone@example.com".into(), vec![ADDRESS]),
        (
            "ftp://example.com/o?e=someone@example.com".into(),
            vec![ADDRESS],
        ),
        (
            "https://example.com/o?e=someone@example.com".into(),
            vec![ADDRESS],
        ),
        (
            "https://example.com/o?e=SOMEONE@Example.com".into(),
            vec![ADDRESS],
        ),
        (
            "https://example.com/o?e=someone%40example.com".into(),
            vec![ADDRESS],
        ),
        (
            "https://example.com/o?e=someone%40EXAMPLE.com".into(),
            vec![ADDRESS],
        ),
        (
            "https://example.com/o?e=someone%2540example.com".into(),
            vec![ADDRESS],
        ),
        (
            "https://example.com/o/someone@example.com/p.gif".into(),
            vec![ADDRESS],
        ),
        (
            "https://example.com/o?e=someone@example.com".into(),
            vec!["SOMEONE@example.com"],
        ),
        (
            "https://example.com/o?e=someone@example.com".into(),
            vec![" someone@example.com "],
        ),
        (
            "https://example.com/o?e=someone@example.com".into(),
            vec!["other@example.com", ADDRESS],
        ),
        (
            "https://example.com/o?e=other@example.com".into(),
            vec![ADDRESS],
        ),
        ("https://someone.example.com/x.png".into(), vec![ADDRESS]),
        ("https://someone@example.com/x.png".into(), vec![ADDRESS]),
        ("https://example.com/o?e=someone".into(), vec![ADDRESS]),
        ("https://example.com/hello.png".into(), vec![" ", ""]),
        (format!("https://example.com/o?m={md5}"), vec![ADDRESS]),
        (
            format!("https://example.com/o?m={}", md5.to_uppercase()),
            vec![ADDRESS],
        ),
        (format!("https://example.com/o?m={sha}"), vec![ADDRESS]),
        (
            format!("https://example.com/o?m={}", sha.to_uppercase()),
            vec![ADDRESS],
        ),
        (
            format!("https://example.com/o?m={}", &md5[..30]),
            vec![ADDRESS],
        ),
        (
            format!("https://example.com/o?m={md5}"),
            vec!["other@example.com"],
        ),
        (
            format!("https://example.com/o?b={}", standard.trim_end_matches('=')),
            vec![ADDRESS],
        ),
        (format!("https://example.com/o?b={standard}"), vec![ADDRESS]),
        (
            format!("https://example.com/o?b={}", standard.to_lowercase()),
            vec![ADDRESS],
        ),
        (format!("https://example.com/o?b={url_safe}"), vec![ADDRESS]),
        (
            format!("https://example.com/o?b={}", shifted(ADDRESS, 1)),
            vec![ADDRESS],
        ),
        (
            format!("https://example.com/o?b={}", shifted(ADDRESS, 2)),
            vec![ADDRESS],
        ),
        (
            format!("https://example.com/o?b=xx{}yy", shifted(ADDRESS, 2)),
            vec![ADDRESS],
        ),
        (
            format!(
                "https://example.com/o?b={}",
                byte_serialize(standard.as_bytes()).collect::<String>()
            ),
            vec![ADDRESS],
        ),
        (
            format!("https://example.com/o?b={}", &standard[..8]),
            vec![ADDRESS],
        ),
        (format!("https://{host}/o?e={ADDRESS}"), vec![ADDRESS]),
        (format!("https://example.com/o?b={symbols}"), vec![SYMBOLS]),
        (
            format!("https://example.com/o?b={}", symbols.replace('+', "-")),
            vec![SYMBOLS],
        ),
        (
            format!("https://example.com/o?b={}", symbols.replace('+', "%2B")),
            vec![SYMBOLS],
        ),
        (
            format!("https://example.com/o?b={}", symbols.replace('+', "_")),
            vec![SYMBOLS],
        ),
        (format!("https://example.com/o?b={symbols}"), vec![ADDRESS]),
    ];
    urls.iter()
        .map(|(url, addresses)| {
            let recipient = Recipient::new(addresses.iter().copied());
            json!({
                "url": url,
                "addresses": addresses,
                "tracker": tracker_name(by_url(url, &recipient)),
            })
        })
        .collect()
}

fn md5_hex(text: &str) -> String {
    use md5::{Digest, Md5};
    Md5::digest(text)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn sha256_hex(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn one_case_a_line(value: &Value) -> String {
    match value.as_array() {
        Some(cases) => {
            let cases: Vec<String> = cases.iter().map(compact).collect();
            format!("[\n{}\n]", cases.join(",\n"))
        }
        None => compact(value),
    }
}

fn compact(value: &Value) -> String {
    serde_json::to_string(value).expect("the cases are JSON")
}

fn unique(items: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .filter(|item| seen.insert(item.clone()))
        .collect()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

fn brand_domains() -> Vec<String> {
    BRANDS
        .iter()
        .flat_map(|brand| brand.domains.iter().map(|domain| domain.to_string()))
        .collect()
}

fn brand_name_list() -> Vec<String> {
    BRANDS
        .iter()
        .flat_map(|brand| brand.names.iter().map(|name| name.to_string()))
        .collect()
}

fn target_sets() -> Vec<(&'static str, Vec<String>)> {
    let mut standard = brand_domains();
    standard.extend(strings(&[
        "example.org",
        "gmail.com",
        "mel.org",
        "bücher.de",
    ]));
    vec![
        ("none", Vec::new()),
        ("paypal", strings(&["paypal.com"])),
        ("small", strings(&["paypal.com", "ana@example.org"])),
        ("standard", standard),
    ]
}

fn targets(name: &str) -> Targets {
    let (_, entries) = target_sets()
        .into_iter()
        .find(|(set, _)| *set == name)
        .expect("a target set");
    Targets::new(entries)
}

fn target_sets_json() -> Value {
    target_sets()
        .into_iter()
        .map(|(name, entries)| (name.to_string(), json!(entries)))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

fn broad(found: Option<Broad>) -> Value {
    found.map_or(Value::Null, |broad| json!(format!("{broad:?}")))
}

fn host_list() -> Vec<String> {
    let mut hosts = brand_domains();
    hosts.extend(owned(FREE_MAIL));
    hosts.extend(owned(SHARED_HOSTS));
    hosts.extend(owned(CLICK_TRACKERS));
    hosts.extend(strings(&[
        "Mail.Example.COM",
        "example.com",
        "EXAMPLE.COM",
        "example.com.",
        "example.org",
        "www.example.org",
        "Www.Example.org",
        "www.example.org.",
        "badexample.com",
        "amazonaws.com",
        "AmazonAWS.com.",
        "bucket.s3.amazonaws.com",
        "notamazonaws.com",
        "objectstorage.us-ashburn-1.oraclecloud.com",
        "ObjectStorage.EU-Frankfurt-1.OracleCloud.com.",
        "objectstorage.oraclecloud.com",
        "oraclecloud.com",
        "us-ashburn-1.oraclecloud.com",
        "console.us-ashburn-1.oraclecloud.com",
        "ns.objectstorage.us-ashburn-1.oci.customer-oci.com",
        "google.com",
        "www.google.com",
        "maps.google.com",
        "mail.example.com",
        "live.com",
        "dropboxusercontent.com",
        "example..com",
        "",
        ".",
        ".com",
        "-example.com",
        "exa_mple.com",
        "example.c",
        "example.123",
        "localhost",
        "localhost.",
        "localhost.localdomain",
        "router",
        "com",
        "COM",
        "net",
        "co.uk",
        "co.uk.",
        "uk",
        "mail.example.co.uk",
        "a.b.c.d.example.co.uk",
        "gov.uk",
        "service.gov.uk",
        "co.jp",
        "example.co.jp",
        "com.au",
        "example.com.au",
        "kawasaki.jp",
        "foo.kawasaki.jp",
        "bar.foo.kawasaki.jp",
        "city.kawasaki.jp",
        "www.city.kawasaki.jp",
        "ck",
        "foo.ck",
        "www.ck",
        "www.www.ck",
        "pvt.k12.ma.us",
        "a.pvt.k12.ma.us",
        "github.io",
        "alice.github.io",
        "shop.alice.github.io",
        "gitlab.io",
        "x.gitlab.io",
        "github.com",
        "blogspot.com",
        "x.blogspot.com",
        "appspot.com",
        "my.appspot.com",
        "herokuapp.com",
        "app.herokuapp.com",
        "cloudfront.net",
        "x.cloudfront.net",
        "vercel.app",
        "x.vercel.app",
        "netlify.app",
        "x.netlify.app",
        "pages.dev",
        "workers.dev",
        "web.app",
        "firebaseapp.com",
        "azurewebsites.net",
        "x.azurewebsites.net",
        "bucket.s3.amazonaws.com",
        "amazonaws.com",
        "Docs.Google.com",
        "docs.google.com.",
        "www.google.com",
        "google.com.br",
        "www.google.com.br",
        "google.co.uk",
        "www.google.co.uk",
        "google.de",
        "www.google.de",
        "notgoogle.com",
        "amazon.com.evil.example",
        "nam02.safelinks.protection.outlook.com",
        "eur01.safelinks.protection.outlook.com",
        "u123.ct.sendgrid.net",
        "u1.ct.sendgrid.net.",
        "Click.List-Manage.com",
        "notsendgrid.net",
        "iterable.com",
        "evil.example",
        "shop.example",
        "garden.example",
        "example",
        "192.0.2.7",
        "192.0.2.7.",
        "192.168.1.1",
        "[2001:db8::1]",
        "2001:db8::1",
        "3232235777",
        "[::1]",
        "::1",
        "::ffff:192.0.2.7",
        "[::ffff:192.0.2.7]",
        "2001:DB8::ABCD",
        "[2001:DB8::ABCD]",
        "1.2.3.4.example",
        "home.arpa",
        "x.home.arpa",
        "in-addr.arpa",
        "1.0.0.127.in-addr.arpa",
        "onion",
        "x.onion",
        "example.test",
        "example.invalid",
        "example.local",
        "museum",
        "example.museum",
        "me",
        "app",
        "lt",
        "mp",
        "gle",
        "co",
        "x.co",
        "ly",
        "xn--bcher-kva.de",
        "bücher.de",
        "BÜCHER.DE",
        "bucher.de",
        "news.xn--bcher-kva.example",
        "xn--e1afmkfd.xn--p1ai",
        "пример.рф",
        "рф",
        "xn--p1ai",
        "example.рф",
        "москва.рф",
        "中国",
        "xn--fiqs8s",
        "example.中国",
        "公司.cn",
        "xn--pple-43d.com",
        "\u{0430}pple.com",
        "b\u{00fc}cher.\u{0430}pple.de",
        "xn--80ak6aa92e.com",
        "\u{0430}\u{0440}\u{0440}\u{04CF}\u{0435}.com",
        "xn--pypal-4ve.com",
        "p\u{0430}ypal.com",
        "xn--ktzen-4ve.com",
        "k\u{0430}tzen.com",
        "xn--caf-dma.de",
        "café.de",
        "ümlaut.de",
        "faß.de",
        "xn--fa-hia.de",
        "straße.de",
        "ﬁle.com",
        "ｅｘａｍｐｌｅ．ｃｏｍ",
        "example\u{3002}com",
        "ex\u{200D}ample.com",
        "xn--example-.com",
        "xn--.com",
        "xn--vi8h.ws",
        "i\u{2764}\u{FE0F}.ws",
        "\u{03B1}\u{03B2}\u{03B3}.gr",
        "\u{05E9}\u{05DC}\u{05D5}\u{05DD}.co.il",
        "\u{0645}\u{062B}\u{0627}\u{0644}.\u{0645}\u{0635}\u{0631}",
        "\u{D55C}\u{AD6D}.kr",
        "\u{65E5}\u{672C}.jp",
        "\u{3072}\u{3089}\u{304C}\u{306A}.jp",
        "rnel.org",
        "mel.org",
        "rnicrosoft.com",
        "paypa1.com",
        "paypai.com",
        "mail.paypai.com",
        "papyal.com",
        "paypall.com",
        "exampl.org",
        "gmai1.com",
        "aps.com",
        "paypa1.org",
        "contoso.example",
        "glenmoor-pay.example",
        "quillmoor.example",
        "selfiexmedia.com",
        "example.net",
        "billing.example.net",
    ]));
    hosts.extend(strings(&[
        "cloud.int.apple",
        "foo.cloud.int.apple",
        "r.cloud.int.apple",
        "x.r.cloud.int.apple",
        "us-west-1.r.cloud.int.apple",
        "x.us-west-1.r.cloud.int.apple",
        "a.x.us-west-1.r.cloud.int.apple",
        "XN--BCHER-KVA.DE",
        "xn--Bcher-kva.de",
        "xn--bcher-kva.xn--p1ai",
        "Bücher.DE",
        "xn--a.com",
        "xn---abc.com",
        "xn--bcher-kvaé.de",
        "ｘｎ－－bcher-kva.de",
        "e\u{0301}.com",
        "\u{0301}a.com",
        "a\u{0345}.gr",
        "\u{2167}.com",
        "\u{01C5}.com",
        "\u{1E9E}.de",
        "\u{03C2}.gr",
        "\u{03A3}.gr",
        "\u{0130}.com",
        "\u{2121}.com",
        "\u{2460}.com",
        "\u{2488}.com",
        "\u{1100}\u{1161}.kr",
        "\u{0958}.in",
        "a\u{FFFD}.com",
        "\u{E000}.com",
        "\u{1F600}.com",
        "exa mple.com",
        "a\u{FF0E}b.com",
        "\u{3002}",
        "a\u{3002}",
        "a\u{200C}b.com",
        "\u{05D0}1.com",
        "1\u{05D0}.com",
        "\u{05D0}a.com",
        "a\u{05D0}.com",
        "\u{05D0}\u{05B7}.com",
        "\u{05D0}.example",
        "\u{05D0}.1com",
        "\u{0627}\u{0661}1.com",
        "\u{0627}\u{0661}.com",
        "8.-\u{0627}x",
        "XN--a-8sb32mzze._",
        "a._\u{0937}\u{05D0}._z.com",
        "c\u{034F}\u{4E2D}\u{1F600}.-8.\u{05D1}\u{0323}\u{0323}_.com",
    ]));
    for label in [
        "e\u{0301}",
        "a\u{200D}b",
        "\u{0915}\u{094D}\u{200D}\u{0937}",
        "\u{0628}\u{200C}\u{0628}",
        "a\u{200C}b",
        "\u{0301}a",
        "ABC\u{00FC}",
        "b\u{00FC}cher\u{00AD}",
        "\u{05D0}a",
        "\u{FFFD}x",
    ] {
        let encoded = idna::punycode::encode_str(label).expect("a label to encode");
        hosts.push(format!("xn--{encoded}.com"));
    }
    for hidden in HIDDEN {
        hosts.push(format!("Pay{hidden}Pal.com"));
        hosts.push(format!("mail.Pay{hidden}Pal.com"));
    }
    unique(hosts)
}

fn hosts() -> Value {
    host_list()
        .into_iter()
        .map(|host| {
            json!({
                "host": host,
                "registrable": registrable(&host),
                "is_public_suffix": is_public_suffix(&host),
                "shown_host": shown_host(&host),
                "host_of": host_of(&host),
                "address_domain": address_domain(&host),
                "mixed_script": mixed_script(&host),
                "unicode": idna::domain_to_unicode(&host).0,
                "invisible": invisible(&host),
                "too_broad_sender": broad(too_broad_sender(&host)),
                "too_broad_site": broad(too_broad_site(&host)),
                "approvable_site": approvable_site(&host).ok(),
                "approvable_site_refused": broad(approvable_site(&host).err()),
                "is_shared_host": is_shared_host(&host),
                "is_click_tracker": is_click_tracker(&host),
            })
        })
        .collect()
}

fn address_list() -> Vec<String> {
    let mut list = strings(&[
        "Ana@Mail.Example.COM",
        "desk@xn--bcher-kva.de",
        "root@localhost.",
        "j\u{043E}e@example.com",
        "j\u{03BF}e@example.com",
        "jo\u{200D}e@example.com",
        "\u{0438}v\u{0430}\u{043D}@example.com",
        "\u{0438}\u{0432}\u{0430}\u{043D}.2@example.com",
        "\u{0438}\u{0432}\u{0430}\u{043D}@example.com",
        "joe.smith@example.com",
        "\u{5C71}\u{7530}\u{305F}\u{308D}\u{3046}jo@example.com",
        "\u{5C71}\u{305F}\u{D55C}@example.com",
        "\u{5C71}\u{7530}\u{30AB}\u{30BF}@example.jp",
        "\u{97D3}\u{570B}\u{D55C}\u{AD6D}@example.kr",
        "\u{D55C}\u{AD6D}@example.kr",
        "\u{3072}\u{3089}\u{304C}\u{306A}a@example.jp",
        "\u{03B1}\u{03BB}\u{03AD}\u{03BE}\u{03B7}\u{03C2}@example.gr",
        "\u{03B1}lex@example.com",
        "\u{FF4A}\u{FF4F}\u{FF45}@example.com",
        "\u{FF4A}oe@example.com",
        "\u{05E9}\u{05DC}\u{05D5}\u{05DD}@example.co.il",
        "\u{05E9}a@example.co.il",
        "\u{0645}a@example.com",
        "\u{0430}\u{0440}\u{0440}\u{04CF}\u{0435}@example.com",
        "\u{0585}x@example.com",
        "123@example.com",
        "user+tag@example.com",
        "\"quoted name\"@example.com",
        "billing@xn--pple-43d.com",
        "anna@xn--bcher-kva.de",
        "anna@bücher.de",
        "x@\u{0430}pple.com",
        "d\u{200B}esk@xn--bcher-kva.example",
        "ana\u{202E}@example.com",
        "a\u{200B}na@example.com",
        "news.example",
        "xn--bcher-kva.de",
        "no-at-sign",
        "@example.com",
        "a@",
        "a@b@c.com",
        "Joe@EXAMPLE.com.",
        " spaced@example.com ",
        "x@[192.0.2.1]",
        "x@192.0.2.1",
        "ana@ymail.com",
        "ana@gmai1.com",
        ME,
    ]);
    for hidden in HIDDEN {
        list.push(format!("x@Pay{hidden}Pal.com"));
        list.push(format!("x@mail.Pay{hidden}Pal.com"));
    }
    unique(list)
}

fn addresses() -> Value {
    address_list()
        .into_iter()
        .map(|address| {
            let local = address.rsplit_once('@').map_or("", |(local, _)| local);
            json!({
                "address": address,
                "shown_address": shown_address(&address),
                "address_domain": address_domain(&address),
                "host_of": host_of(&address),
                "local_single_script": local.is_single_script(),
                "invisible": invisible(&address),
            })
        })
        .collect()
}

fn swapped(text: &str, swaps: &[(char, char)], all: bool) -> Option<String> {
    let mut changed = false;
    let result: String = text
        .chars()
        .map(|c| match swaps.iter().find(|(from, _)| *from == c) {
            Some((_, to)) if all || !changed => {
                changed = true;
                *to
            }
            _ => c,
        })
        .collect();
    changed.then_some(result)
}

const CYRILLIC: &[(char, char)] = &[
    ('a', '\u{0430}'),
    ('e', '\u{0435}'),
    ('o', '\u{043E}'),
    ('p', '\u{0440}'),
    ('c', '\u{0441}'),
    ('x', '\u{0445}'),
    ('y', '\u{0443}'),
    ('i', '\u{0456}'),
    ('A', '\u{0410}'),
    ('B', '\u{0412}'),
    ('C', '\u{0421}'),
    ('E', '\u{0415}'),
    ('H', '\u{041D}'),
    ('K', '\u{041A}'),
    ('M', '\u{041C}'),
    ('O', '\u{041E}'),
    ('P', '\u{0420}'),
    ('S', '\u{0405}'),
    ('T', '\u{0422}'),
    ('X', '\u{0425}'),
];

const GREEK: &[(char, char)] = &[
    ('A', '\u{0391}'),
    ('B', '\u{0392}'),
    ('E', '\u{0395}'),
    ('H', '\u{0397}'),
    ('I', '\u{0399}'),
    ('K', '\u{039A}'),
    ('M', '\u{039C}'),
    ('N', '\u{039D}'),
    ('O', '\u{039F}'),
    ('P', '\u{03A1}'),
    ('T', '\u{03A4}'),
    ('X', '\u{03A7}'),
    ('Y', '\u{03A5}'),
    ('Z', '\u{0396}'),
    ('o', '\u{03BF}'),
    ('v', '\u{03BD}'),
    ('i', '\u{03B9}'),
    ('u', '\u{03C5}'),
];

const LOOK_ALIKE_LATIN: &[(char, char)] = &[('l', 'I'), ('o', '0'), ('i', '1'), ('m', 'n')];

fn disguises(name: &str) -> Vec<String> {
    let full_width: String = name
        .chars()
        .map(|c| match c {
            '!'..='~' => char::from_u32(c as u32 + 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect();
    let mut chars = name.chars();
    let first: String = chars.next().into_iter().collect();
    let rest: String = chars.collect();
    let middle = name.len() / 2;
    let split = (0..=middle)
        .rev()
        .find(|at| name.is_char_boundary(*at))
        .unwrap_or(0);
    let mut found = vec![
        name.to_uppercase(),
        name.to_lowercase(),
        full_width,
        format!("{first}\u{200D}{rest}"),
        format!("{}\u{200B}{}", &name[..split], &name[split..]),
        format!("{name} Support"),
        format!("Your{name}"),
        format!("{name}s"),
        name.replace('m', "rn"),
    ];
    for (swaps, all) in [
        (CYRILLIC, false),
        (CYRILLIC, true),
        (GREEK, false),
        (GREEK, true),
        (LOOK_ALIKE_LATIN, false),
    ] {
        found.extend(swapped(name, swaps, all));
    }
    found
}

fn text_list() -> Vec<String> {
    let names = brand_name_list();
    let mut list = names.clone();
    for name in &names {
        list.extend(disguises(name));
    }
    list.extend(strings(&[
        "P\u{0430}yPal",
        "\u{FF30}\u{FF41}\u{FF59}\u{FF30}\u{FF41}\u{FF4C}",
        "Pay\u{200D}Pal",
        "PAYPAI",
        "PayPaI",
        "Paypal Holdings",
        "NETFLIX",
        "COINBASE",
        "irs",
        "AMAZON",
        "Modern Times",
        "Purchase Desk",
        "Upstairs",
        "Chat&Talk",
        "PayPal&Co",
        "Chase Lee",
        "Chase Bank",
        "Office 365 Admin",
        "AT&T Billing",
        "Microsoft 365",
        "OneDrive Notice",
        "Microsofty",
        "paypal support",
        "Ana Lopez",
        "Ana López",
        "Ana\u{200B} Lopez",
        "\u{0418}\u{0432}\u{0430}\u{043D}",
        "DocuSign\u{200B} ana@example.net",
        "support@billing.example.net",
        "ana@example.com",
        "Ana (ana@mail.example.com)",
        "write service@paypal.com!",
        "(ana@example.com).",
        "notices@glenmoor-pay.example",
        "Outlook Users",
        "Microsoft PayPal",
        "Hiking Club",
        "x\u{E0041}",
        "\u{FEFF}x\u{E0041}",
        "A\u{200B}B",
        "ﬁ",
        "\u{2167}",
        "\u{1D40F}\u{1D41A}\u{1D432}\u{1D40F}\u{1D41A}\u{1D425}",
        "\u{0130}stanbul",
        "\u{03A3}\u{039F}\u{03A6}\u{0399}\u{0391}\u{03A3}",
        "Stra\u{00DF}e",
        "\u{212A}elvin",
        "Pay  Pal",
        "Pay\u{00A0}Pal",
        "Pay\u{3000}Pal",
        "  PayPal  ",
        "\u{5C71}\u{7530}\u{305F}\u{308D}\u{3046}",
        "\u{5C71}\u{305F}\u{D55C}",
        "pay\u{10D4A}al",
        "\u{10D4A}\u{10D4B}",
        "\u{16D43}\u{16D44}",
        "\u{16D68}",
        "\u{11382}\u{113C9}",
        "\u{1E5D0}\u{1E5D1}",
        "a\u{1E5D1}",
        "\u{16100}\u{16121}",
        "\u{A7DD}",
        "\u{AB6C}",
        "\u{1DF95}",
        "\u{0558}",
        "\u{1CCD6}",
        "",
    ]));
    unique(list)
}

fn texts() -> Value {
    text_list()
        .into_iter()
        .map(|text| {
            let folded = Folded::new(&text);
            let named: Vec<&str> = brand_names()
                .iter()
                .filter(|(_, _, name)| folded.names(name))
                .map(|(_, name, _)| *name)
                .collect();
            json!({
                "text": text,
                "lowercase": text.to_lowercase(),
                "skeleton": skeleton(&text).collect::<String>(),
                "single_script": text.is_single_script(),
                "scripts": script_names(AugmentedScriptSet::for_str(&text)),
                "invisible": invisible(&text),
                "visible": visible(&text),
                "folded_by_shape": folded.by_shape,
                "folded_by_letter": folded.by_letter,
                "brand_names_matched": named,
                "brand_named": brand_named(&text).map(|brand| brand.names[0]),
            })
        })
        .collect()
}

fn normalization_list() -> Vec<String> {
    let scalars = table_scalars();
    let pieces = |scalars: Vec<char>, piece: &dyn Fn(char) -> String, size: usize| {
        scalars
            .chunks(size)
            .map(|chunk| {
                chunk
                    .iter()
                    .map(|c| piece(*c))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect::<Vec<_>>()
    };
    let hangul = ('\u{AC00}'..='\u{D7A3}').step_by(97).chain(['\u{D7A3}']);
    let changed = scalars
        .iter()
        .copied()
        .filter(|c| changes(*c))
        .chain(hangul)
        .collect();
    let marks = scalars
        .iter()
        .copied()
        .filter(|c| canonical_combining_class(*c) != 0)
        .collect();
    let in_case = scalars
        .iter()
        .copied()
        .filter(|c| {
            let classes = case_classes(*c);
            classes.ignorable || classes.cased
        })
        .collect();
    let mut list = pieces(changed, &|c| c.to_string(), 48);
    list.extend(pieces(
        marks,
        &|c| format!("q\u{0301}{c}\u{0316}\u{0334}"),
        32,
    ));
    list.extend(pieces(
        in_case,
        &|c| format!("A\u{03A3}{c} A{c}\u{03A3}"),
        32,
    ));
    list.extend(strings(&[
        "e\u{0301}",
        "E\u{0301}\u{0327}",
        "a\u{0328}\u{0301}",
        "a\u{0301}\u{0328}",
        "\u{0045}\u{0302}\u{0301}",
        "\u{1E9B}\u{0323}",
        "\u{0958}",
        "\u{0344}",
        "\u{0F73}",
        "\u{FB2C}",
        "\u{212B}",
        "A\u{030A}\u{0301}",
        "\u{1100}\u{1161}",
        "\u{1100}\u{1161}\u{11A8}",
        "\u{AC00}\u{11A8}",
        "\u{1100}\u{0301}\u{1161}",
        "\u{3131}\u{314F}",
        "\u{FB01}",
        "\u{FB03}",
        "\u{2167}",
        "\u{1E9E}",
        "Stra\u{00DF}e",
        "\u{0130}stanbul",
        "\u{01C5}",
        "\u{039F}\u{0394}\u{039F}\u{03A3}",
        "\u{039F}\u{0394}\u{039F}\u{03A3} \u{039F}\u{0394}\u{039F}\u{03A3}.",
        "\u{03A3}\u{0391}",
        "\u{03A3}",
        "A\u{03A3}",
        "A\u{03A3}'",
        "A\u{03A3}'B",
        "A'\u{03A3}",
        "A\u{03A3}\u{0301}",
        "A.\u{03A3}",
        "1\u{03A3}",
        "\u{03A3}\u{03A3}",
        "\u{0558}",
        "\u{A7DD}",
        "\u{AB6C}",
        "\u{1DF95}",
        "\u{105C0}\u{105C9}",
        "\u{11382}\u{113C9}",
        "\u{16D67}\u{16D67}",
        "\u{16121}",
        "\u{1CCD6}",
    ]));
    unique(list)
}

fn normalization() -> Value {
    normalization_list()
        .into_iter()
        .map(|text| {
            json!({
                "text": text,
                "nfd": text.nfd().collect::<String>(),
                "nfkc": text.nfkc().collect::<String>(),
                "lowercase": text.to_lowercase(),
            })
        })
        .collect()
}

fn typos(word: &str) -> Vec<String> {
    let letters: Vec<char> = word.chars().collect();
    let mut found = Vec::new();
    for at in 0..letters.len() {
        let mut dropped = letters.clone();
        dropped.remove(at);
        found.push(dropped.into_iter().collect());
        let mut doubled = letters.clone();
        doubled.insert(at, letters[at]);
        found.push(doubled.into_iter().collect());
        let mut changed = letters.clone();
        changed[at] = if letters[at] == 'x' { 'y' } else { 'x' };
        found.push(changed.into_iter().collect());
        if at + 1 < letters.len() {
            let mut turned = letters.clone();
            turned.swap(at, at + 1);
            found.push(turned.into_iter().collect());
        }
    }
    found
}

fn one_edits() -> Value {
    let mut pairs: Vec<(String, String)> = [
        ("paypa1", "paypal"),
        ("paypai", "paypal"),
        ("papyal", "paypal"),
        ("paypall", "paypal"),
        ("exampl", "example"),
        ("rnicrosoft", "microsoft"),
        ("bucher", "bücher"),
        ("пример", "прнмер"),
        ("", ""),
        ("", "a"),
        ("a", ""),
        ("a", "a"),
        ("a", "b"),
        ("ab", "ba"),
        ("abc", "acb"),
        ("abcd", "abdc"),
        ("abcd", "badc"),
        ("abc", "abcde"),
        ("aa", "a"),
        ("aaa", "aa"),
        ("aaaa", "aa"),
        ("abca", "abda"),
        ("abc", "xyz"),
        ("abab", "baba"),
        ("aab", "abb"),
        ("abcabc", "abcab"),
        ("abcabc", "abcbc"),
        ("abba", "baab"),
        ("p\u{0430}ypal", "paypal"),
        ("e\u{0301}x", "\u{00E9}x"),
    ]
    .iter()
    .map(|(a, b)| (a.to_string(), b.to_string()))
    .collect();
    for domain in brand_domains() {
        let label = domain.split('.').next().unwrap_or("").to_string();
        for typo in typos(&label) {
            pairs.push((typo, label.clone()));
        }
    }
    let mut seen = HashSet::new();
    pairs
        .into_iter()
        .filter(|pair| seen.insert(pair.clone()))
        .map(|(a, b)| json!({"a": a, "b": b, "one_edit": one_edit(&a, &b)}))
        .collect()
}

fn tested_look_alikes() -> Vec<String> {
    strings(&[
        "paypa1.com",
        "paypai.com",
        "papyal.com",
        "paypall.com",
        "paypal.com",
        "paypa1.org",
        "exampl.org",
        "example.org",
        "xn--pple-43d.com",
        "\u{0430}pple.com",
        "rnicrosoft.com",
        "xn--ktzen-4ve.com",
        "xn--caf-dma.de",
        "rnel.org",
        "mel.org",
        "xn--bcher-kva.de",
        "bücher.de",
        "bucher.de",
        "aps.com",
        "ups.com",
        "ymail.com",
        "gmai1.com",
        "gmail.com",
        "unrelated.com",
        "xn--pypal-4ve.com",
        "PayPal.com",
        "paypal",
        "",
        "evil.example",
    ])
}

fn look_alike_domains() -> Vec<String> {
    let mut domains = tested_look_alikes();
    for domain in brand_domains() {
        let Some((label, suffix)) = domain.split_once('.') else {
            continue;
        };
        for typo in typos(label) {
            domains.push(format!("{typo}.{suffix}"));
        }
        for (swaps, all) in [(CYRILLIC, false), (CYRILLIC, true), (GREEK, false)] {
            if let Some(swapped) = swapped(label, swaps, all) {
                let host = format!("{swapped}.{suffix}");
                domains.push(idna::domain_to_ascii(&host).unwrap_or(host.clone()));
                domains.push(host);
            }
        }
    }
    domains.extend(host_list().iter().filter_map(|host| registrable(host)));
    unique(domains)
}

fn look_alikes() -> Value {
    let mut found = Vec::new();
    for (set, _) in target_sets() {
        let targets = targets(set);
        let domains = if set == "standard" {
            look_alike_domains()
        } else {
            tested_look_alikes()
        };
        for domain in &domains {
            found.push(json!({
                "targets": set,
                "domain": domain,
                "like": targets.look_alike(domain),
            }));
        }
    }
    found.into()
}

fn warnings_json(found: &[Warning]) -> Value {
    found.iter().map(warning_json).collect()
}

fn warning_json(warning: &Warning) -> Value {
    let mut value = match warning {
        Warning::Brand { brand, domain } => {
            json!({"kind": "Brand", "brand": brand, "domain": domain})
        }
        Warning::Invisible => json!({"kind": "Invisible"}),
        Warning::AddressInName { domain } => json!({"kind": "AddressInName", "domain": domain}),
        Warning::FakeReply => json!({"kind": "FakeReply"}),
        Warning::LookAlike { domain, like } => {
            json!({"kind": "LookAlike", "domain": domain, "like": like})
        }
        Warning::MixedScript { from } => json!({"kind": "MixedScript", "from": from}),
        Warning::OwnDomain { domain } => json!({"kind": "OwnDomain", "domain": domain}),
    };
    value["text"] = json!(warning.text());
    value
}

fn name_warning_cases() -> Value {
    let mut pairs: Vec<(String, String)> = [
        ("DocuSign", "docs.signing@gmail.com"),
        ("Ana\u{200B} Lopez", "ana@example.com"),
        ("notices@glenmoor-pay.example", "mail@quillmoor.example"),
        ("Ana Lopez", "a\u{200B}na@example.com"),
        ("Chase Lee", "chase@chase.com"),
        ("Chase Lee", "chase@example.com"),
        ("Chase", "alerts@alerts.chase.com"),
        ("Ana Lopez", "ana@example.com"),
        ("Office 365 Admin", "admin@example.com"),
        ("AT&T Billing", "billing@example.com"),
        ("Paypal Holdings", "news@paypal.com"),
        ("support@billing.example.net", "x@example.com"),
        ("ana@example.com", "ana@example.com"),
        ("Ana (ana@mail.example.com)", "ana@example.com"),
        ("write service@paypal.com!", "x@paypal.com"),
        ("(ana@example.com).", "ana@example.com"),
        ("DocuSign", "alerts@xn--bcher-kva.example"),
        ("DocuSign", "news@docusign.com"),
        ("Outlook Users", "ana@contoso.example"),
        ("Microsoft PayPal", "news@microsoft.com"),
        ("PayPal", "x@pay\u{200B}pal.com"),
        ("PayPal", "x"),
        ("PayPal", ""),
    ]
    .iter()
    .map(|(name, address)| (name.to_string(), address.to_string()))
    .collect();
    for text in text_list() {
        for address in ["billing@evil.example", "service@paypal.com"] {
            pairs.push((text.clone(), address.to_string()));
        }
    }
    let mut seen = HashSet::new();
    pairs
        .into_iter()
        .filter(|pair| seen.insert(pair.clone()))
        .map(|(name, address)| {
            json!({
                "name": name,
                "address": address,
                "warnings": warnings_json(&name_warnings(&name, &address)),
            })
        })
        .collect()
}

fn account() -> Account {
    Account {
        address: ME.into(),
        ..Account::default()
    }
}

fn message(id: &str, refs: &[&str], from: &str, minute: u32) -> Message {
    serde_json::from_value(json!({
        "mailbox": "INBOX",
        "uid": minute,
        "message_id": format!("<{id}>"),
        "in_reply_to": refs.last().map(|r| format!("<{r}>")),
        "references": refs.iter().map(|r| format!("<{r}>")).collect::<Vec<_>>(),
        "from": {"name": null, "address": from},
        "to": [{"name": null, "address": ME}],
        "cc": [],
        "subject": if refs.is_empty() { "Lunch" } else { "Re: Lunch" },
        "date": format!("2026-11-09T12:{minute:02}:00Z"),
        "text": "",
        "attachments": [],
        "seen": false,
        "partial": false,
    }))
    .expect("a message")
}

fn named(name: &str, address: &str) -> Message {
    let mut message = message("a", &[], address, 1);
    if let Some(from) = message.from.as_mut() {
        from.name = Some(name.to_string());
    }
    message
}

fn person(address: &str) -> zirbe_store::Person {
    zirbe_store::Person {
        name: None,
        address: address.into(),
        claimed: None,
    }
}

fn mailing_list(id: &str, name: &str, post: Option<&str>) -> List {
    List {
        id: id.into(),
        name: name.into(),
        post: post.map(str::to_string),
    }
}

fn describe(message: &Message) -> Value {
    let people = |people: &[zirbe_store::Person]| -> Vec<String> {
        people.iter().map(|person| person.address.clone()).collect()
    };
    json!({
        "message_id": message.message_id,
        "in_reply_to": message.in_reply_to,
        "references": message.references,
        "mailbox": message.mailbox,
        "in_sent": message.in_sent,
        "date": message.date.to_rfc3339(),
        "subject": message.subject,
        "from": message.from.as_ref().map(|from| json!({
            "name": from.name,
            "claimed": from.claimed,
            "address": from.address,
        })),
        "to": people(&message.to),
        "cc": people(&message.cc),
        "list": message.list,
        "mailing_list": message.mailing_list.as_ref().map(|list| json!({
            "id": list.id,
            "name": list.name,
            "post": list.post,
        })),
        "reaction": message.reaction,
        "receipt": message.receipt.map(receipt_name),
    })
}

fn receipt_name(receipt: Receipt) -> &'static str {
    match receipt {
        Receipt::Authenticated => "Authenticated",
        Receipt::Unauthenticated => "Unauthenticated",
    }
}

struct Scene {
    name: String,
    messages: Vec<Message>,
    known: Vec<&'static str>,
    written_to: Vec<&'static str>,
}

fn scene(name: &str, messages: Vec<Message>) -> Scene {
    Scene {
        name: name.into(),
        messages,
        known: Vec::new(),
        written_to: Vec::new(),
    }
}

fn stranger_reply() -> Message {
    let mut reply = message("b", &["a"], "sam@example.com", 2);
    if let Some(from) = reply.from.as_mut() {
        from.name = Some("Sam".into());
    }
    reply
}

fn sender_scenes() -> Vec<Scene> {
    let mut scenes = Vec::new();
    for (name, address) in [
        ("PayPal", "x@pay\u{200B}pal.com"),
        ("Chase", "alerts@alerts.chase.com"),
        ("Chase Lee", "chase@chase.com"),
        ("Chase Lee", "chase@example.com"),
        ("DocuSign", "docs.signing@gmail.com"),
        ("Office 365 Admin", "admin@example.com"),
        ("AT&T Billing", "billing@example.com"),
        ("Purchase Desk", "desk@example.com"),
        ("Upstairs", "up@example.com"),
        ("Chat&Talk", "talk@example.com"),
        ("PayPal&Co", "co@example.com"),
        ("Paypal Holdings", "news@paypal.com"),
        ("Modern Times", "news@evil.example"),
        ("Joe", "j\u{043E}e@example.com"),
        ("Joe", "joe@example.com"),
        (
            "\u{0418}\u{0432}\u{0430}\u{043D}",
            "\u{0438}\u{0432}\u{0430}\u{043D}@example.com",
        ),
        ("Ana\u{200B} Lopez", "ana@example.com"),
        ("Ana Lopez", "ana\u{202E}@example.com"),
        ("support@billing.example.net", "x@example.com"),
        ("ana@example.com", "ana@example.com"),
        ("Ana (ana@mail.example.com)", "ana@example.com"),
        ("write service@paypal.com!", "x@paypal.com"),
        ("(ana@example.com).", "ana@example.com"),
        ("DocuSign", ME),
        ("Billing", "service@paypa1.com"),
        ("Billing", "service@mail.paypai.com"),
        ("Billing", "service@papyal.com"),
        ("Billing", "service@paypall.com"),
        ("Ana", "ana@exampl.org"),
        ("Billing", "billing@xn--pple-43d.com"),
        ("Billing", "billing@\u{0430}pple.com"),
        ("Billing", "billing@rnicrosoft.com"),
        ("Ana", "ana@xn--ktzen-4ve.com"),
        ("Ana", "ana@k\u{0430}tzen.com"),
        ("Anna", "anna@xn--caf-dma.de"),
        ("Mel", "mel@rnel.org"),
        ("Anna", "anna@xn--bcher-kva.de"),
        ("Anna", "anna@bücher.de"),
        ("Anna", "anna@bucher.de"),
        ("Shipping", "track@aps.com"),
        ("Shipping", "track@ups.com"),
        ("Billing", "service@paypal.com"),
        ("Billing", "service@paypa1.org"),
        ("Ana", "ana@example.org"),
        ("Ana", "ana@ymail.com"),
        ("Ana", "ana@gmai1.com"),
        ("Yamada", "\u{5C71}\u{305F}\u{D55C}@example.com"),
        ("PayPal", "billing@mail.Pay\u{00AD}Pal.com"),
    ] {
        scenes.push(scene(
            &format!("{name} <{address}>"),
            vec![named(name, address)],
        ));
    }
    for name in [
        "P\u{0430}yPal",
        "\u{FF30}\u{FF41}\u{FF59}\u{FF30}\u{FF41}\u{FF4C}",
        "Pay\u{200D}Pal",
        "PAYPAI",
        "PayPaI",
        "NETFLIX",
        "COINBASE",
        "irs",
        "AMAZON",
    ] {
        scenes.push(scene(
            &format!("{name} <billing@evil.example>"),
            vec![named(name, "billing@evil.example")],
        ));
    }
    let mut claimed = named("chase@example.com", "chase@example.com");
    if let Some(from) = claimed.from.as_mut() {
        from.claimed = Some("Chase Bank".into());
    }
    scenes.push(scene("a claimed name replaced by the view", vec![claimed]));
    scenes.push(scene("a stranger's reply", vec![stranger_reply()]));
    let mut subject_only = named("Sam", "sam@example.com");
    subject_only.subject = "RE: Invoice".into();
    scenes.push(scene("a reply subject alone", vec![subject_only]));
    let mut reaction = message("b", &["a"], "sam@example.com", 2);
    if let Some(from) = reaction.from.as_mut() {
        from.name = Some("DocuSign".into());
    }
    reaction.reaction = Some("\u{1F44D}".into());
    scenes.push(scene(
        "a reaction",
        vec![named("Sam", "sam@example.com"), reaction],
    ));
    scenes.push(scene(
        "a reply to the sender's own earlier message",
        vec![message("a", &[], "sam@example.com", 1), stranger_reply()],
    ));
    let mut group = stranger_reply();
    group.to = vec![person("parents@example.net")];
    scenes.push(scene("a group reply not naming the user", vec![group]));
    let mut cc = stranger_reply();
    cc.to = vec![person("parents@example.net")];
    cc.cc = vec![person(ME)];
    scenes.push(scene("a reply copying the user", vec![cc]));
    let mut forward = stranger_reply();
    forward.subject = "Fwd: Lunch".into();
    scenes.push(scene("a forward", vec![forward]));
    let mut fresh = stranger_reply();
    fresh.subject = "Lunch".into();
    scenes.push(scene("headers without a reply subject", vec![fresh]));
    let mut mine = message("a", &[], ME, 1);
    mine.in_sent = true;
    mine.mailbox = "INBOX.Sent".into();
    mine.to = vec![person("sam@example.com")];
    scenes.push(scene(
        "a reply after the user wrote",
        vec![mine, stranger_reply()],
    ));
    let mut written = scene("a reply from someone written to", vec![stranger_reply()]);
    written.written_to = vec!["sam@example.com"];
    scenes.push(written);
    let mut capitals = stranger_reply();
    if let Some(from) = capitals.from.as_mut() {
        from.address = "Sam@Example.COM".into();
    }
    let mut written = scene(
        "a reply from someone written to, in capitals",
        vec![capitals],
    );
    written.written_to = vec!["sam@example.com"];
    scenes.push(written);
    let mut known = scene("a reply from a known sender", vec![stranger_reply()]);
    known.known = vec!["sam@example.com"];
    scenes.push(known);
    let mut listed = stranger_reply();
    listed.list = true;
    scenes.push(scene("list mail", vec![listed]));
    let mut posted = stranger_reply();
    posted.mailing_list = Some(mailing_list("dev.example.com", "dev", None));
    scenes.push(scene("a mailing list post", vec![posted]));
    let mut own = named("DocuSign\u{200B} ana@example.net", ME);
    own.subject = "Re: Lunch".into();
    own.in_sent = true;
    scenes.push(scene("the user's own mail", vec![own]));
    let mut known_sender = scene(
        "a known sender",
        vec![named("DocuSign", "docs.signing@gmail.com")],
    );
    known_sender.known = vec!["docs.signing@gmail.com"];
    scenes.push(known_sender);
    let received = |mut message: Message, receipt: Receipt| {
        message.receipt = Some(receipt);
        message
    };
    let signed_in = || {
        let mut own = received(message("own", &[], ME, 0), Receipt::Authenticated);
        own.subject = "Note to self".into();
        own
    };
    let outside =
        |name: &str, address: &str| received(named(name, address), Receipt::Unauthenticated);
    scenes.push(scene(
        "own domain from outside",
        vec![signed_in(), outside("IT Desk", "it@example.org")],
    ));
    scenes.push(scene(
        "own subdomain from outside",
        vec![signed_in(), outside("IT Desk", "it@mail.Example.ORG")],
    ));
    scenes.push(scene(
        "own address from outside",
        vec![signed_in(), outside("Me", ME)],
    ));
    scenes.push(scene(
        "own domain from outside before any sign-in is seen",
        vec![outside("IT Desk", "it@example.org")],
    ));
    let mut unsigned = signed_in();
    unsigned.receipt = Some(Receipt::Unauthenticated);
    scenes.push(scene(
        "own domain from outside when the user's own mail came unsigned",
        vec![unsigned, outside("IT Desk", "it@example.org")],
    ));
    scenes.push(scene(
        "own domain signed in",
        vec![
            signed_in(),
            received(named("Ana", "ana@example.org"), Receipt::Authenticated),
        ],
    ));
    scenes.push(scene(
        "own domain with no record",
        vec![signed_in(), named("Ana", "ana@example.org")],
    ));
    scenes.push(scene(
        "another domain from outside",
        vec![signed_in(), outside("Ana", "ana@example.com")],
    ));
    let mut known_spoof = scene(
        "a known sender at the own domain from outside",
        vec![signed_in(), outside("DocuSign", "it@example.org")],
    );
    known_spoof.known = vec!["it@example.org"];
    scenes.push(known_spoof);
    scenes.push(scene(
        "a brand at the own domain from outside",
        vec![signed_in(), outside("DocuSign", "it@example.org")],
    ));
    let mut copy = outside("Me", ME);
    copy.in_sent = true;
    scenes.push(scene("the user's own sent copy", vec![signed_in(), copy]));
    scenes
}

fn sender_warnings() -> Value {
    let targets = targets("standard");
    sender_scenes()
        .into_iter()
        .map(|scene| {
            let newest = scene.messages.last().and_then(|m| m.message_id.clone());
            let inputs: Vec<Value> = scene.messages.iter().map(describe).collect();
            let homes: HashMap<String, Vec<String>> = home(&account(), &scene.messages)
                .map(|domains| (account().key(), domains))
                .into_iter()
                .collect();
            let found = thread(scene.messages, &account(), &HashSet::new());
            let conversation = found.iter().find(|conversation| {
                conversation
                    .messages
                    .iter()
                    .any(|held| held.message_id == newest)
            });
            let written_to: HashSet<String> =
                scene.written_to.iter().map(|a| a.to_string()).collect();
            let known = |address: &str| scene.known.contains(&address);
            let own = |address: &str| account().owns(address);
            let mine = |message: &Message| message.in_sent;
            let judge = Judge::new(&known, &own, &mine, &written_to, &targets, &homes);
            let judged = conversation.map(|conversation| {
                let found = warnings(conversation, &judge);
                json!({
                    "members": conversation
                        .members
                        .iter()
                        .map(|member| member.address.clone())
                        .collect::<Vec<_>>(),
                    "messages": conversation
                        .messages
                        .iter()
                        .zip(&found)
                        .map(|(message, warnings)| {
                            let mut held = describe(message);
                            held["mine"] = json!(mine(message));
                            held["warnings"] = warnings_json(warnings);
                            held
                        })
                        .collect::<Vec<_>>(),
                })
            });
            json!({
                "name": scene.name,
                "account": ME,
                "own": [ME],
                "homes": homes,
                "known": scene.known,
                "written_to": scene.written_to,
                "targets": "standard",
                "mine": "in_sent",
                "messages": inputs,
                "conversation": judged,
            })
        })
        .collect()
}

fn sites(approved: &[&str], vouched: Option<&str>) -> Sites {
    Sites {
        approved: strings(approved),
        vouched: vouched.map(str::to_string),
    }
}

fn site_cases() -> Value {
    let tested: Vec<(Vec<&str>, Option<&str>, &str)> = vec![
        (vec![], Some("amazon.com"), "www.amazon.com"),
        (vec![], Some("amazon.com"), "amazon.com.evil.example"),
        (vec!["docs.google.com"], None, "docs.google.com"),
        (vec![], Some("google.com"), "docs.google.com"),
        (vec!["example.org"], None, "Www.Example.org"),
        (vec!["example.org"], None, "badexample.org"),
        (vec![], None, "example.org"),
        (vec![], Some("gmail.com"), "mail.gmail.com"),
        (vec![], Some("github.io"), "alice.github.io"),
        (vec![], Some("dropbox.com"), "www.dropbox.com"),
        (vec!["dropbox.com"], Some("gmail.com"), "example.org"),
        (vec!["example.org"], None, "www.example.org."),
        (
            vec!["nam02.safelinks.protection.outlook.com"],
            None,
            "nam02.safelinks.protection.outlook.com",
        ),
        (vec!["sendgrid.net"], None, "u1.ct.sendgrid.net"),
        (vec!["iterable.com"], None, "links.iterable.com"),
        (vec![], Some("sendgrid.net"), "u1.ct.sendgrid.net"),
        (vec![], Some("Amazon.com."), "www.amazon.com"),
        (vec![], Some("amazon.com"), "amazon.com"),
        (vec![], Some("mail.amazon.com"), "www.amazon.com"),
        (vec![], Some("ana@amazon.com"), "www.amazon.com"),
        (vec![], Some("com"), "example.com"),
        (vec![], Some("co.uk"), "example.co.uk"),
        (vec![], Some("example.co.uk"), "shop.example.co.uk"),
        (vec!["co.uk"], None, "example.co.uk"),
        (vec!["EXAMPLE.ORG."], None, "example.org"),
        (vec!["www.example.org"], None, "example.org"),
        (vec!["bücher.de"], None, "xn--bcher-kva.de"),
        (vec!["xn--bcher-kva.de"], None, "xn--bcher-kva.de"),
        (vec![], Some("bücher.de"), "www.xn--bcher-kva.de"),
        (vec![], Some("xn--bcher-kva.de"), "www.xn--bcher-kva.de"),
        (vec!["192.0.2.7"], None, "192.0.2.7"),
    ];
    let mut cases: Vec<(Vec<String>, Option<String>, String)> = tested
        .into_iter()
        .map(|(approved, vouched, host)| {
            (
                strings(&approved),
                vouched.map(str::to_string),
                host.to_string(),
            )
        })
        .collect();
    for host in host_list() {
        cases.push((vec!["example.org".into(), host.clone()], None, host.clone()));
        cases.push((Vec::new(), Some(host.clone()), host));
    }
    cases
        .into_iter()
        .map(|(approved, vouched, host)| {
            let sites = Sites {
                approved: approved.clone(),
                vouched: vouched.clone(),
            };
            json!({
                "approved": approved,
                "vouched": vouched,
                "host": host,
                "approves": sites.approves(&host),
            })
        })
        .collect()
}

fn url_hosts() -> Value {
    let mut urls = strings(&[
        "https://example.com",
        "https://Example.COM.",
        "https://www.example.org/path?q=1#top",
        "HTTPS://EXAMPLE.ORG",
        "https://example.org:8080",
        "https://example.org:443",
        "https://example.org:/x",
        "https://example.org:",
        "https://example.org:99999",
        "https://example.org:65535",
        "https://example.org:65536",
        "https://example.org:12a",
        "https://example.org:\u{FF10}",
        "https://example.org:80\\x",
        "https://user:pw@example.org",
        "https://user@example.org",
        "https://@example.org",
        "https://@/x",
        "https://@",
        "https://user@",
        "https://:@example.org",
        "https://:@",
        "https://::@",
        "https://a@b@example.org",
        "https://ex@mple.org@evil.example",
        "https://evil.example\\@good.example",
        "https://good.example#@evil.example",
        "https://good.example?@evil.example",
        "https:////example.org",
        "https:\\\\example.org\\x",
        "https:/example.org",
        "https:example.org",
        "https:",
        "https://",
        "https:///x",
        "https://exa mple.org",
        "https://exa\tmple.org",
        "https://exa\nmple.org",
        "  https://example.org  ",
        "\u{1}https://example.org\u{1}",
        "\t https://example.org \n",
        "https://exa\u{7F}mple.org",
        "https://\u{0}x.example",
        "https://%65xample.org",
        "https://ex%41mple.org",
        "https://ex%zzample.org",
        "https://ex%2Fample.org",
        "https://ex%25ample.org",
        "https://ex%5Emple.org",
        "https://ex%2eample.org",
        "https://%C3%BCcher.de",
        "https://%FFcher.de",
        "https://%C3cher.de",
        "https://ex%ample.org",
        "https://exa^mple.org",
        "https://exa|mple.org",
        "https://exa<mple.org",
        "https://exa>mple.org",
        "https://exa[mple.org",
        "https://exa]mple.org",
        "https://exa*mple.org",
        "https://exa_mple.org",
        "https://exa\"mple.org",
        "https://exa'mple.org",
        "https://exa{mple.org",
        "https://exa`mple.org",
        "https://exa~mple.org",
        "https://exa!mple.org",
        "https://exa$mple.org",
        "https://exa&mple.org",
        "https://exa=mple.org",
        "https://exa+mple.org",
        "https://exa,mple.org",
        "https://exa;mple.org",
        "https://b\u{00FC}cher.de",
        "https://B\u{00DC}CHER.de",
        "https://xn--bcher-kva.de",
        "https://XN--BCHER-KVA.DE.",
        "https://\u{FF45}\u{FF58}\u{FF41}\u{FF4D}\u{FF50}\u{FF4C}\u{FF45}\u{FF0E}\u{FF43}\u{FF4F}\u{FF4D}",
        "https://exa\u{FF05}2fmple.com",
        "https://a\u{FF0F}b.com",
        "https://a\u{FF1F}b.com",
        "https://a\u{FF20}b.com",
        "https://a\u{FF03}b.com",
        "https://a\u{FF1A}b.com",
        "https://a\u{3002}b.com",
        "https://a\u{2024}b.com",
        "https://pay\u{200B}pal.com",
        "https://\u{00AD}example.com",
        "https://a\u{200D}b.com",
        "https://a\u{200C}b.com",
        "https://xn--.com",
        "https://xn--a.com",
        "https://xn--a-.com",
        "https://xn--zca.de",
        "https://fa\u{00DF}.de",
        "https://a..b.com",
        "https://.example.com",
        "https://example.com..",
        "https://..",
        "https://.",
        "https://-example.com",
        "https://example-.com",
        "https://ab--cd.com",
        "https://xn--pple-43d.com",
        "https://\u{0430}pple.com",
        "https://\u{05D0}.com",
        "https://\u{05D0}1.com",
        "https://1\u{05D0}.com",
        "https://\u{0627}\u{0644}\u{0639}\u{0631}\u{0628}\u{064A}\u{0629}.example",
        "https://\u{4F8B}\u{3048}.\u{30C6}\u{30B9}\u{30C8}",
        "https://\u{01C5}.com",
        "https://\u{2167}.com",
        "https://\u{2460}.com",
        "https://\u{0301}a.com",
        "https://a\u{FFFD}b.com",
        "https://127.0.0.1",
        "https://127.0.0.1.",
        "https://127.0.0.1:8080/x",
        "https://0x7f.1",
        "https://0X7F.0.0.1",
        "https://0177.0.0.1",
        "https://2130706433",
        "https://127.1",
        "https://1.2.3.4.5",
        "https://1.2.3.256",
        "https://256.1.1.1",
        "https://1.2.65536",
        "https://1.16777216",
        "https://4294967295",
        "https://4294967296",
        "https://0x100000000",
        "https://0xffffffff",
        "https://09.1.1.1",
        "https://08",
        "https://0x",
        "https://0x.0x.0",
        "https://00",
        "https://example.1",
        "https://example.0x1",
        "https://example.09",
        "https://example.1.",
        "https://1.example",
        "https://1.2.3.4.example",
        "https://0xg.1",
        "https://\u{FF11}\u{FF12}\u{FF17}.0.0.1",
        "https://127.0.0.1\u{3002}",
        "https://[::1]",
        "https://[::1]:8080",
        "https://[2001:DB8::1]",
        "https://[2001:db8:0:0:1:0:0:1]",
        "https://[2001:db8::1:0:0:1]",
        "https://[0:0:0:0:0:0:0:0]",
        "https://[1:0:0:0:0:0:0:0]",
        "https://[1::]",
        "https://[::]",
        "https://[1:2:3:4:5:6:7:8]",
        "https://[1:2:3:4:5:6:7:8:9]",
        "https://[1:2:3:4:5:6:7::]",
        "https://[1::2::3]",
        "https://[::ffff:192.168.0.1]",
        "https://[::127.0.0.1]",
        "https://[::1.2.3]",
        "https://[::1.2.3.4.5]",
        "https://[::1.2.3.256]",
        "https://[::01.2.3.4]",
        "https://[::0.0.0.0]",
        "https://[1.2.3.4]",
        "https://[12345::]",
        "https://[:1]",
        "https://[::1",
        "https://[::1]x",
        "https://[::1]:x",
        "https://::1",
        "https://[]",
        "https://[g::]",
        "https://[0:0::0:1]",
        "https://[1:0:1:0:1:0:1:0]",
        "https://[1:0:0:1:0:0:0:1]",
        "http://example.org:80",
        "ws://example.org",
        "wss://Example.org:443/x",
        "ftp://example.org:21",
        "ftp://user@example.org",
        "foo://Example.COM/x",
        "foo://b\u{00FC}cher.de",
        "foo://exa%zzmple",
        "foo://exa%41mple",
        "foo://exa mple",
        "foo://exa^mple",
        "foo://exa<mple",
        "foo://exa\\mple",
        "foo://exa\u{7F}mple",
        "foo://exa\u{1F}mple",
        "foo://[::1]",
        "foo://[::1",
        "foo://a:b@host.example:12/x",
        "foo://host.example:port",
        "foo://host.example:",
        "foo:///x",
        "foo://",
        "foo://@host.example",
        "foo://user@",
        "foo://:12",
        "foo:x",
        "foo:/x",
        "mailto:ana@example.com",
        "mailto://ana@example.com",
        "javascript://example.com/%0Aalert(1)",
        "data:text/html,hello",
        "file://example.com/x",
        "FILE://Example.COM/x",
        "file://localhost/x",
        "file://LOCALHOST/x",
        "file:///x",
        "file://C:/x",
        "file://C|/x",
        "file://C:",
        "file:/x",
        "file:x",
        "file:\\\\server.example\\x",
        "file://exa mple/x",
        "file://127.1/x",
        "file://[::1]/x",
        "file://\u{00FC}ber.example/x",
        "1https://example.com",
        "+https://example.com",
        "ht tp://example.com",
        "h-t.t+p://example.com",
        "https\u{0131}://example.com",
        "example.com",
        "",
        "://example.com",
        "https://example.org/a/./b/../c",
        "https://example.org/a/%2e/b/%2E%2e/c/.%2E/d",
        "https://example.org/..",
        "https://example.org/a/..",
        "https://example.org/a/.",
        "https://example.org/a/b/../../../c",
        "https://example.org/a\\b\\..\\c",
        "https://example.org/a b?c d#e f",
        "https://example.org/\u{00E9}?\u{00E9}#\u{00E9}",
        "https://example.org/{}^`|\"<>",
        "https://example.org/?'\"<>`{}",
        "foo://example.org/?'\"<>`{}",
        "https://example.org/#'\"<>`{}",
        "https://example.org/%zz%41%",
        "https://example.org/path/",
        "https://example.org//double//",
        "https://example.org/a%2fb/c",
        "https://example.org/\u{0}x\u{1F}\u{7F}",
        "https://example.org/?\u{0}\u{7F}",
        "https://example.org/#\u{0}\u{7F}",
        "https://example.org/?x#frag?y#z",
        "https://example.org#",
        "https://example.org?",
        "https://example.org?#",
        "https://example.org:443/x?y#z",
        "http://example.org:80/",
        "https://example.org/?a=1&b=2&a=3",
        "https://example.org/?a+b=c%20d&&e&=f&g=",
        "https://example.org/?q=%C3%A9%FF",
        "https://example.org/?q=%c3%a9",
        "https://example.org/?q=%F0%9F",
        "https://example.org/?q=%E2%82&r=%E2%82%AC",
        "https://example.org/?%C3%28=1",
        "https://example.org/?q=%ED%A0%80",
        "https://example.org/?q=a%2Bb+c",
        "https://example.org/?a=%26&b=%3D",
        "https://example.org/?a=b=c",
        "https://example.org/?%=%",
        "https://example.org/?=",
        "https://example.org/?&",
        "https://example.org/?a&b",
        "https://example.org/?q=\u{1F600}",
        "https://example.org/?*-._~!$'()@/:,;",
        "https://example.org/?utm_source=x#top",
        "https://user:pa ss@example.org/",
        "https://us%er:p@ss@example.org",
        "https://user:@example.org",
        "https://:pass@example.org",
        "https://\u{00E9}:\u{00E9}@example.org",
        "https://a:b:c@example.org",
        "foo:opaque path ",
        "foo:opaque path #f",
        "foo:opaque path ?q",
        "foo:opaque\u{00E9}\u{7F}",
        "foo://host",
        "foo://host/",
        "foo:////x",
        "foo:/.//x",
        "foo:/a/../..//x",
        "web+demo:/.//not-a-host/",
        "foo://host/a/../b",
        "foo://host/a\\b",
        "foo://h%C3%A9st/x",
        "foo://h\u{00E9}st/x",
        "file:///C:/x/../..",
        "file:///C|/x",
        "file:/C:/x/..",
        "file://host/C:/x",
        "file:c:\\x",
        "file:///a/../../b",
        "file://localhost/C:/x/..",
        "file:///C:",
        "file:///c:/x?q#f",
        "file:C|",
        "file:C:\u{00E9}x",
        "file:C:\n\u{00E9}x",
        "file:C:\t%zz",
        "javascript:alert(1)",
        "javascript:alert(1) ",
        "mailto:a@b.example?subject=hi there",
        "data:,a b ",
        "about:blank",
    ]);
    urls.extend(
        host_list()
            .into_iter()
            .map(|host| format!("https://{host}")),
    );
    unique(urls)
        .into_iter()
        .map(|address| {
            let parsed = url::Url::parse(&address).ok();
            let read = |reader: fn(&url::Url) -> Value| parsed.as_ref().map_or(Value::Null, reader);
            json!({
                "url": address,
                "parses": parsed.is_some(),
                "host": read(|url| json!(url.host_str())),
                "host_kind": read(|url| json!(url.host().map(|host| match host {
                    url::Host::Domain(_) => "domain",
                    url::Host::Ipv4(_) => "ipv4",
                    url::Host::Ipv6(_) => "ipv6",
                }))),
                "serialized": read(|url| json!(url.as_str())),
                "scheme": read(|url| json!(url.scheme())),
                "username": read(|url| json!(url.username())),
                "password": read(|url| json!(url.password())),
                "port": read(|url| json!(url.port())),
                "path": read(|url| json!(url.path())),
                "segments": read(|url| json!(url.path_segments().map(Iterator::collect::<Vec<_>>))),
                "query": read(|url| json!(url.query())),
                "fragment": read(|url| json!(url.fragment())),
                "pairs": read(|url| json!(url.query_pairs().collect::<Vec<_>>())),
                "without_query": read(|url| {
                    let mut url = url.clone();
                    url.set_query(None);
                    json!(url.as_str())
                }),
                "pairs_rewritten": read(|url| {
                    let mut rewritten = url.clone();
                    rewritten.query_pairs_mut().clear().extend_pairs(url.query_pairs());
                    json!(rewritten.as_str())
                }),
            })
        })
        .collect()
}

fn site_match_cases() -> Value {
    [
        ("example.com", "example.com"),
        ("example.com", "www.Example.com"),
        ("example.com", "badexample.com"),
        ("www.example.com", "example.com"),
        ("example.com.", "www.example.com"),
        ("Example.COM", "example.com."),
        ("", "example.com"),
        ("", ""),
        ("com", "example.com"),
        ("bücher.de", "www.bücher.de"),
        ("bücher.de", "www.xn--bcher-kva.de"),
    ]
    .iter()
    .map(
        |(entry, host)| json!({"entry": entry, "host": host, "matches": site_matches(entry, host)}),
    )
    .collect()
}

fn link_json(link: &Link) -> Value {
    json!({
        "address": link.address,
        "host": link.host,
        "written": link.written,
        "approved": link.approved,
        "approve": link.approve,
        "tracking": link.tracking,
        "shared": link.shared,
        "cleaned": link.cleaned,
        "opens_at_once": link.opens_at_once(),
        "warnings": link
            .warnings
            .iter()
            .map(|warning| link_warning_json(warning, &link.host))
            .collect::<Vec<_>>(),
    })
}

fn link_warning_json(warning: &LinkWarning, host: &str) -> Value {
    let mut value = match warning {
        LinkWarning::Numeric => json!({"kind": "Numeric"}),
        LinkWarning::Encoded { shown } => json!({"kind": "Encoded", "shown": shown}),
        LinkWarning::WordPress => json!({"kind": "WordPress"}),
        LinkWarning::LookAlike { like } => json!({"kind": "LookAlike", "like": like}),
        LinkWarning::OutsideBrand { brand, tracking } => {
            json!({"kind": "OutsideBrand", "brand": brand, "tracking": tracking})
        }
        LinkWarning::Unfollowed => json!({"kind": "Unfollowed"}),
    };
    value["text"] = json!(warning.text(host));
    value
}

fn encoded(inner: &str) -> String {
    byte_serialize(inner.as_bytes()).collect()
}

fn google(inner: &str) -> String {
    format!("https://www.google.com/url?q={}", encoded(inner))
}

fn safelink(inner: &str) -> String {
    format!(
        "https://nam02.safelinks.protection.outlook.com/?url={}&data=x",
        encoded(inner)
    )
}

fn nested(levels: usize, start: &str, wrap: fn(&str) -> String) -> String {
    (0..levels).fold(start.to_string(), |inner, _| wrap(&inner))
}

struct LinkCase {
    href: String,
    text: &'static str,
    approved: Vec<&'static str>,
    vouched: Option<&'static str>,
    claimed: Option<&'static str>,
    targets: &'static str,
}

fn link(href: impl Into<String>, text: &'static str) -> LinkCase {
    LinkCase {
        href: href.into(),
        text,
        approved: Vec::new(),
        vouched: None,
        claimed: None,
        targets: "none",
    }
}

impl LinkCase {
    fn approved(mut self, approved: &[&'static str]) -> LinkCase {
        self.approved = approved.to_vec();
        self
    }

    fn vouched(mut self, vouched: &'static str) -> LinkCase {
        self.vouched = Some(vouched);
        self
    }

    fn claimed(mut self, claimed: &'static str) -> LinkCase {
        self.claimed = Some(claimed);
        self
    }

    fn targets(mut self, targets: &'static str) -> LinkCase {
        self.targets = targets;
        self
    }
}

fn wrapper_hrefs() -> Vec<String> {
    let mut hrefs = strings(&[
        "https://nam02.safelinks.protection.outlook.com/?url=https%3A%2F%2Fwww.example.org%2Fa&data=x",
        "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fexample.org%2Fdoc%3Futm_medium%3Demail&data=x",
        "https://nam02.safelinks.protection.outlook.com/?url=evil.example%2Flogin&data=x",
        "https://nam02.safelinks.protection.outlook.com/?url=%2F%2Fevil.example%2Flogin",
        "https://nam02.safelinks.protection.outlook.com/?data=x",
        "https://nam02.safelinks.protection.outlook.com/?url=javascript%3Aalert(1)",
        "https://nam02.safelinks.protection.outlook.com/?url=ftp%3A%2F%2Fevil.example%2F",
        "https://nam02.safelinks.protection.outlook.com/?url=https%3A%2F%2F",
        "https://nam02.safelinks.protection.outlook.com/?URL=https%3A%2F%2Fevil.example%2F",
        "https://nam02.safelinks.protection.outlook.com/?url=https://evil.example/a?b=1&c=2",
        "https://NAM02.SafeLinks.Protection.Outlook.com./?url=https%3A%2F%2Fevil.example%2F",
        "https://safelinks.protection.outlook.com/?url=https%3A%2F%2Fevil.example%2F",
        "https://evil.safelinks.protection.outlook.com.evil.example/?url=https%3A%2F%2Fexample.org%2F",
        "https://www.google.com/url?q=https://xn--pple-43d.com/login",
        "https://www.google.co.uk/url?q=evil.example",
        "https://google.com/url?sa=t",
        "https://google.com/url?q=https://evil.example/",
        "https://www.google.co.uk/url?q=https://evil.example/",
        "https://www.google.de/url?url=https://evil.example/",
        "https://www.google.com/url/?q=https://evil.example/",
        "https://www.google.com/URL?q=https://evil.example/",
        "https://www.google.com/Url//?q=https://evil.example/",
        "https://www.google.com/url?q=&url=https://evil.example/",
        "https://www.google.com/url?url=https://example.org/&q=https://evil.example/",
        "https://www.google.com/url?q=https%3A%2F%2Fevil.example%2F%3Fa%3D1%26b%3D2",
        "https://www.google.com/url?q=http://evil.example/",
        "https://www.google.com/url?q=HTTPS://EVIL.EXAMPLE/",
        "https://www.google.com/search?q=https://evil.example/",
        "https://www.google.com/url/x?q=https://evil.example/",
        "https://notgoogle.com/url?q=https://evil.example/",
        "https://google.evil.example/url?q=https://example.org/",
        "https://mail.google.com/url?q=https://evil.example/",
        "https://www.google.com.br/url?q=https://evil.example/",
        "https://google/url?q=https://evil.example/",
        "https://googleusercontent.com/url?q=https://evil.example/",
    ]);
    hrefs.push(nested(5, "https://evil.example/login", google));
    hrefs.push(nested(6, "https://evil.example/login", google));
    hrefs.push(nested(5, "https://evil.example/login", safelink));
    hrefs.push(nested(6, "https://evil.example/login", safelink));
    hrefs.push(nested(5, "https://example.org/end", google));
    hrefs.push(nested(50, "https://example.org/end", google));
    hrefs.push(google(&safelink(&google("https://evil.example/mixed"))));
    hrefs
}

fn plain_hrefs() -> Vec<String> {
    strings(&[
        "https://evil.example/x",
        "https://www.paypal.com/signin?x=1",
        "https://login.example.net/",
        "https://click.mybank.com/x",
        "https://example.com/",
        "https://www.example.com/account",
        "https://www.example.org/a",
        "https://www.example.org/",
        "https://www.example.org/wp-admin/x",
        "https://garden.example/a",
        "http://192.0.2.7/login",
        "http://192.0.2.7/",
        "http://192.0.2.7./x",
        "http://3221225991/",
        "http://0xC0000207/",
        "http://[2001:db8::1]/",
        "http://3232235777/login",
        "http://0x7f.1/",
        "http://[::1]/",
        "http://[2001:db8::1]:8080/a",
        "https://xn--pypal-4ve.com/",
        "https://xn--pple-43d.com/",
        "https://аpple.com/",
        "https://bücher.de/",
        "https://xn--e1afmkfd.xn--p1ai/",
        "https://shop.example/wp-content/uploads/a.html",
        "https://shop.example/blog/WP-Admin/x",
        "https://shop.example/wp-contented/a",
        "https://shop.example/wp-includes",
        "https://shop.example/a/wp-admin%2Fx",
        "https://shop.example/wp-admin/",
        "https://paypa1.com/",
        "https://www.paypal.com/",
        "https://docs.google.com/forms/d/x",
        "https://docs.google.com./forms/x",
        "https://login.microsoftonline.com/",
        "https://login.microsoftonline.com./",
        "https://u123.ct.sendgrid.net/ls/click?x",
        "https://u1.ct.sendgrid.net./ls/click",
        "https://u1.ct.sendgrid.net/a",
        "https://links.iterable.com/a",
        "https://shop.alice.github.io/x",
        "https://alice.github.io/",
        "https://github.io/",
        "https://bit.ly/x",
        "https://Evil.Example./x",
        "https://shop.example/a",
        "https://shop.example/item?id=7&utm_source=mail&fbclid=abc",
        "https://shop.example/item?UTM_Source=mail&FBCLID=abc",
        "https://shop.example/item?utm_source=mail",
        "https://shop.example/item?q=a+b&utm_source=x",
        "https://shop.example/item?q=a%20b&utm_source=x",
        "https://shop.example/item?q=%C3%A9&gclid=1",
        "https://shop.example/item?a=1&a=2&mc_eid=x#frag",
        "https://shop.example/item?&&utm_campaign=x&",
        "https://shop.example/item?x",
        "https://shop.example/item?",
        "https://user:pass@shop.example/a",
        "https://shop.example:8443/a",
        "HTTPS://SHOP.EXAMPLE/A",
        "  https://shop.example/padded  ",
        "https://shop.example/a b",
        "https://shop.example/é",
        "https://www.amazon.com/gp/x",
        "https://amazon.com.evil.example/",
        "https://www.microsoft.com.evil.example/",
        "https://account.microsoft.com/",
        "https://evil.example/",
        "https://example.co.uk/",
        "https://co.uk/",
        "https://localhost/",
        "http://localhost:8080/",
        "https://example/",
        "mailto:a@example.com",
        "javascript:alert(1)",
        "not a link",
        "",
        "file:///etc/passwd",
        "data:text/html,hi",
        "ftp://files.example/a",
        "//evil.example/a",
        "https://",
        "https:///path",
    ])
}

fn link_case_list() -> Vec<LinkCase> {
    let mut cases = vec![
        link("https://evil.example/x", "www.paypal.com"),
        link("https://www.paypal.com/signin?x=1", "paypal.com"),
        link("https://login.example.net/", "https://www.mybank.com/login"),
        link("https://click.mybank.com/x", "mybank.com."),
        link("https://example.com/", "here."),
        link("https://example.com/", "Read the story"),
        link(
            "https://example.com/",
            "javascript://evil.example/%0Aalert(1)",
        ),
        link(
            "https://nam02.safelinks.protection.outlook.com/?url=https%3A%2F%2Fwww.example.org%2Fa&data=x",
            "Read more",
        )
        .approved(&["example.org"]),
        link(
            "https://www.google.com/url?q=https://xn--pple-43d.com/login",
            "Sign in",
        ),
        link("https://docs.google.com/forms/d/x", "").approved(&["docs.google.com"]),
        link("https://www.example.org/", "").approved(&["docs.google.com"]),
        link("https://docs.google.com./forms/x", ""),
        link("https://login.microsoftonline.com./", "").claimed("Microsoft 365"),
        link("https://shop.example/a", "paypal.com@evil.example"),
        link("https://shop.example/a", "paypal.com%2F@evil.example"),
        link("https://shop.example/a", "paypal.com:443@evil.example"),
        link("https://shop.example/a", "https://paypal.com@evil.example/login"),
        link("https://evil.example/x", "(paypal.com)"),
        link("https://Evil.Example./x", "www.paypal.com"),
        link("https://www.example.com/account", "example.com"),
        link("https://www.example.org/a", "").approved(&["example.org"]),
        link("https://www.example.org/wp-admin/x", "").approved(&["example.org"]),
        link("https://garden.example/a", "").approved(&["example.org"]),
        link("https://evil.example/", "").claimed("Microsoft 365").targets("paypal"),
        link("https://evil.example/", "").claimed("OneDrive Notice").targets("paypal"),
        link("https://login.microsoftonline.com/", "")
            .claimed("Microsoft 365")
            .targets("paypal"),
        link("https://evil.example/", "").claimed("Microsofty").targets("paypal"),
        link("https://u123.ct.sendgrid.net/ls/click?x", "")
            .claimed("Microsoft 365")
            .targets("paypal"),
        link("https://www.amazon.com/gp/x", "").vouched("amazon.com"),
        link("https://www.amazon.com/gp/x", "").vouched("Amazon.com."),
        link("https://docs.google.com/forms/d/x", "").vouched("google.com"),
        link("https://evil.example/x", "Visit www.paypal.com today"),
        link("https://evil.example/x", "https://paypal.com/login"),
        link("https://evil.example/x", "http://paypal.com"),
        link("https://evil.example/x", "ftp://paypal.com"),
        link("https://evil.example/x", "paypal.c"),
        link("https://evil.example/x", "paypal.c0m"),
        link("https://evil.example/x", "xn--pple-43d.com"),
        link("https://evil.example/x", "аpple.com"),
        link("https://evil.example/x", "bücher.de"),
        link("https://evil.example/x", "evil.example"),
        link("https://www.evil.example/x", "evil.example"),
        link("https://evil.example/x", "www.evil.example"),
        link("https://evil.example/x", "login.evil.example"),
        link("https://evil.example/x", "192.0.2.7"),
        link("http://192.0.2.7/x", "").approved(&["192.0.2.7"]),
        link("http://192.0.3.7/x", "").approved(&["192.0.2.7"]),
        link("http://192.0.2.7./x", "").approved(&["192.0.2.7"]),
        link("http://0xC0000207/", "").approved(&["192.0.2.7"]),
        link("http://[2001:db8::1]/", "").approved(&["[2001:db8::1]"]),
        link("https://evil.example/x", "paypal.com."),
        link("https://evil.example/x", "(paypal.com),"),
        link("https://evil.example/x", "paypal.com;"),
        link("https://evil.example/x", "PAYPAL.COM"),
        link(
            "https://evil.example/x",
            "https://www.paypal.com/?utm_source=x",
        ),
        link("https://evil.example/x", "www.paypal.com/wp-admin/"),
        link(google("https://evil.example/x"), "www.paypal.com").approved(&["paypal.com"]),
        link(nested(6, "https://evil.example/login", google), "www.paypal.com"),
        link(nested(6, "https://evil.example/login", google), "")
            .approved(&["google.com"]),
        link(nested(6, "https://evil.example/login", google), "").vouched("google.com"),
        link(nested(6, "https://evil.example/login", safelink), "")
            .approved(&["outlook.com"]),
        link(nested(5, "https://evil.example/login", google), "")
            .approved(&["google.com"]),
    ];
    for href in [
        "https://nam02.safelinks.protection.outlook.com/?url=evil.example%2Flogin&data=x",
        "https://nam02.safelinks.protection.outlook.com/?url=%2F%2Fevil.example%2Flogin",
        "https://nam02.safelinks.protection.outlook.com/?data=x",
        "https://nam02.safelinks.protection.outlook.com/?url=javascript%3Aalert(1)",
    ] {
        cases.push(link(href, "").approved(&["outlook.com"]));
    }
    for href in [
        "https://www.google.co.uk/url?q=evil.example",
        "https://google.com/url?sa=t",
        "https://google.com/url?q=https://evil.example/",
        "https://www.google.co.uk/url?q=https://evil.example/",
        "https://www.google.de/url?url=https://evil.example/",
        "https://www.google.com/url/?q=https://evil.example/",
        "https://www.google.com/URL?q=https://evil.example/",
    ] {
        cases.push(link(href, "").approved(&["google.com", "google.co.uk"]));
    }
    for href in wrapper_hrefs().into_iter().chain(plain_hrefs()) {
        cases.push(link(href.clone(), ""));
        cases.push(link(href.clone(), "").targets("standard"));
        cases.push(
            link(href, "")
                .approved(&["example.org", "evil.example"])
                .vouched("paypal.com")
                .claimed("PayPal")
                .targets("standard"),
        );
    }
    cases
}

fn link_cases() -> Value {
    link_case_list()
        .into_iter()
        .map(|case| {
            let sites = sites(&case.approved, case.vouched);
            let targets = targets(case.targets);
            let judged = judge(&case.href, case.text, &sites, case.claimed, &targets);
            json!({
                "href": case.href,
                "text": case.text,
                "approved": case.approved,
                "vouched": case.vouched,
                "claimed": case.claimed,
                "targets": case.targets,
                "destination": destination(&case.href, case.text).map(String::from),
                "link": judged.as_ref().map(link_json),
            })
        })
        .collect()
}

fn names_site_cases() -> Value {
    [
        ("www.evil.example", "evil.example"),
        ("evil.example", "www.evil.example"),
        ("https://evil.example/a", "login.evil.example"),
        ("login.evil.example", "evil.example"),
        ("Click here", "evil.example"),
        ("paypal.com@evil.example", "evil.example"),
        ("EVIL.EXAMPLE.", "evil.example"),
        ("(evil.example)", "evil.example"),
        ("evil.example,", "evil.example"),
        ("http://evil.example", "evil.example"),
        ("ftp://evil.example", "evil.example"),
        ("evil.e", "evil.e"),
        ("evil.e1", "evil.e1"),
        ("bücher.de", "xn--bcher-kva.de"),
        ("xn--bcher-kva.de", "bücher.de"),
        ("www.www.evil.example", "evil.example"),
        ("", "evil.example"),
        ("192.0.2.7", "192.0.2.7"),
        ("evil.xn--p1ai", "evil.xn--p1ai"),
    ]
    .iter()
    .map(|(text, host)| json!({"text": text, "host": host, "names_site": names_site(text, host)}))
    .collect()
}

fn link_warning_texts() -> Value {
    let mut cases = vec![
        (LinkWarning::Numeric, "192.0.2.7"),
        (
            LinkWarning::Encoded {
                shown: "\u{0430}pple.com".into(),
            },
            "xn--pple-43d.com",
        ),
        (
            LinkWarning::Encoded {
                shown: "пример.рф".into(),
            },
            "xn--e1afmkfd.xn--p1ai",
        ),
        (LinkWarning::WordPress, "shop.example"),
        (
            LinkWarning::LookAlike {
                like: "paypal.com".into(),
            },
            "paypa1.com",
        ),
        (
            LinkWarning::LookAlike {
                like: "paypal.com".into(),
            },
            "xn--pypal-4ve.com",
        ),
        (
            LinkWarning::LookAlike {
                like: "xn--bcher-kva.de".into(),
            },
            "bucher.de",
        ),
        (
            LinkWarning::OutsideBrand {
                brand: "Microsoft".into(),
                tracking: false,
            },
            "evil.example",
        ),
        (
            LinkWarning::OutsideBrand {
                brand: "Microsoft".into(),
                tracking: true,
            },
            "u1.ct.sendgrid.net",
        ),
        (LinkWarning::Unfollowed, "www.google.com"),
    ];
    for host in [
        "xn--bcher-kva.de",
        "pay\u{200B}pal.com",
        "[::1]",
        "xn--pple-43d.com",
    ] {
        cases.push((LinkWarning::Numeric, host));
        cases.push((
            LinkWarning::OutsideBrand {
                brand: "AT&T".into(),
                tracking: true,
            },
            host,
        ));
        cases.push((
            LinkWarning::LookAlike {
                like: "bücher.de".into(),
            },
            host,
        ));
        cases.push((
            LinkWarning::Encoded {
                shown: "b\u{200B}ücher.de".into(),
            },
            host,
        ));
    }
    cases
        .iter()
        .map(|(warning, host)| json!({"host": host, "warning": link_warning_json(warning, host)}))
        .collect()
}

fn warning_texts() -> Value {
    let mut found = vec![
        Warning::Brand {
            brand: "DocuSign".into(),
            domain: "selfiexmedia.com".into(),
        },
        Warning::Invisible,
        Warning::AddressInName {
            domain: "example.net".into(),
        },
        Warning::FakeReply,
        Warning::LookAlike {
            domain: "xn--pple-43d.com".into(),
            like: "apple.com".into(),
        },
        Warning::MixedScript {
            from: "xn--ktzen-4ve.com".into(),
        },
        Warning::MixedScript {
            from: "j\u{043E}e@example.com".into(),
        },
        Warning::OwnDomain {
            domain: "example.org".into(),
        },
    ];
    for domain in [
        "xn--bcher-kva.de",
        "bücher.de",
        "pay\u{200B}pal.com",
        "\u{0430}pple.com",
        "xn--e1afmkfd.xn--p1ai",
        "\u{5C71}\u{305F}\u{D55C}@example.com",
        "d\u{200B}esk@xn--bcher-kva.example",
    ] {
        found.push(Warning::Brand {
            brand: "AT&T".into(),
            domain: domain.into(),
        });
        found.push(Warning::AddressInName {
            domain: domain.into(),
        });
        found.push(Warning::LookAlike {
            domain: domain.into(),
            like: "xn--bcher-kva.de".into(),
        });
        found.push(Warning::MixedScript {
            from: domain.into(),
        });
        found.push(Warning::OwnDomain {
            domain: domain.into(),
        });
    }
    warnings_json(&found)
}

fn broad_reasons() -> Value {
    [
        Broad::PublicSuffix,
        Broad::FreeMail,
        Broad::SharedHost,
        Broad::SharedPart,
        Broad::Forwarder,
    ]
    .iter()
    .map(|broad| json!({"broad": format!("{broad:?}"), "reason": broad.reason()}))
    .collect()
}

fn subjects() -> Value {
    [
        "Re: Lunch",
        "SV: Möte",
        "Antw: Afspraak",
        "Fwd: Re: Lunch",
        "Lunch",
        "Review: draft",
        "SV: VS: Möte",
        "Re: RE: Fwd: Lunch",
        "Re[2]: Lunch",
        "AW: Termin",
        "Fwd lunch",
        "   ",
        "",
        "Re:Lunch",
        "RE : Lunch",
        "Re[x]: Lunch",
        "Re[]: Lunch",
        "Re[12]:",
        "Re[2: Lunch",
        "Fwd:Re: x",
        "re: re:",
        "AW:",
        "Odp: a",
        "YNT: a",
        "RIF: a",
        "VS: a",
        "WG: a",
        "FW: a",
        "Fw: Re: a",
        "Réponse: a",
        "Re: Ünïcödé",
        "  Re:   spaced  ",
        "Re\u{FF1A} x",
        "\u{FF32}\u{FF45}: x",
        "Antwort: x",
        "Re",
        "Sv:Sv:Sv: a",
        "Re: [list] topic",
        "[list] Re: topic",
        "Fwd[3]: a",
    ]
    .iter()
    .map(|subject| {
        json!({
            "subject": subject,
            "normalized": subject_of(subject),
            "is_reply": is_reply(subject),
        })
    })
    .collect()
}

fn poster(from: Option<&str>) -> Message {
    let mut message = message("p", &[], from.unwrap_or("nobody@example.invalid"), 1);
    if from.is_none() {
        message.from = None;
    }
    message
}

fn list_titles() -> Value {
    struct Case {
        id: &'static str,
        name: String,
        deciding: Option<Option<&'static str>>,
        posted: Vec<Option<&'static str>>,
    }
    let case = |id, name: &str, deciding: Option<Option<&'static str>>, posted| Case {
        id,
        name: name.to_string(),
        deciding,
        posted,
    };
    let mut cases = vec![
        case(
            "alerts.evil.example",
            "DocuSign",
            Some(Some("alerts@mail.evil.example")),
            vec![Some("alerts@mail.evil.example")],
        ),
        case(
            "docusign.com",
            "DocuSign",
            Some(Some("alerts@evil.example")),
            vec![Some("alerts@evil.example")],
        ),
        case(
            "docusign.com",
            "DocuSign",
            Some(Some("alerts@xn--bcher-kva.example")),
            vec![Some("alerts@xn--bcher-kva.example")],
        ),
        case(
            "news.docusign.com",
            "DocuSign",
            Some(Some("news@docusign.com")),
            vec![Some("news@docusign.com")],
        ),
        case(
            "news.xn--bcher-kva.example",
            "news.xn--bcher-kva.example",
            Some(Some("news@xn--bcher-kva.example")),
            vec![Some("news@xn--bcher-kva.example")],
        ),
        case(
            "outlook.groups.example",
            "Outlook Users",
            Some(Some("ana@contoso.example")),
            vec![Some("ana@contoso.example"), Some(ME)],
        ),
        case(
            "outlook.groups.example",
            "Outlook Users",
            Some(Some("ana@gmail.com")),
            vec![Some("news@microsoft.com"), Some("ana@gmail.com")],
        ),
        case(
            "deals.groups.example",
            "Microsoft PayPal",
            Some(Some("ana@gmail.com")),
            vec![Some("news@microsoft.com"), Some("ana@gmail.com")],
        ),
        case(
            "deals.groups.example",
            "Microsoft PayPal",
            Some(Some("ana@gmail.com")),
            vec![
                Some("news@microsoft.com"),
                Some("service@paypal.com"),
                Some("ana@gmail.com"),
            ],
        ),
        case(
            "deals.groups.example",
            "Microsoft PayPal",
            Some(Some("service@paypal.com")),
            vec![Some("news@microsoft.com"), Some("service@paypal.com")],
        ),
        case("x.evil.example", "PayPal", Some(None), vec![None]),
        case(
            "x.evil.example",
            "PayPal",
            Some(Some("undisclosed-recipients")),
            vec![Some("undisclosed-recipients")],
        ),
        case("hiking.example.org", "Hiking Club", None, vec![Some(ME)]),
        case("x.evil.example", "PayPal", None, vec![Some(ME)]),
        case(
            "hiking.example.org",
            "Hiking Club",
            Some(Some("ana@example.com")),
            vec![Some("ana@example.com")],
        ),
        case(
            "deals.example",
            "Pay\u{200B}ment Desk",
            Some(Some("ana@example.com")),
            vec![Some("ana@example.com")],
        ),
        case(
            "deals.example",
            "news@other.example",
            Some(Some("ana@example.com")),
            vec![Some("ana@example.com")],
        ),
        case(
            "deals.example",
            "news@example.com",
            Some(Some("ana@example.com")),
            vec![Some("ana@example.com")],
        ),
        case(
            "deals.example",
            "P\u{0430}yPal Deals",
            Some(Some("ana@example.com")),
            vec![Some("ana@example.com"), Some("service@paypal.com")],
        ),
        case(
            "deals.example",
            "PayPal Deals",
            Some(Some("ana@example.com")),
            vec![Some("service@paypal.com"), Some("ana@example.com")],
        ),
        case(
            "deals.example",
            "PayPal Deals",
            Some(Some("ana@pay\u{200B}pal.com")),
            vec![Some("service@paypal.com"), Some("ana@pay\u{200B}pal.com")],
        ),
        case(
            "deals.example",
            "PayPal Deals",
            Some(Some("ana@example.com")),
            vec![None, Some("ana@example.com")],
        ),
        case(
            "DEALS.EXAMPLE",
            "deals.example",
            Some(Some("ana@example.com")),
            vec![Some("ana@example.com")],
        ),
    ];
    for name in brand_name_list() {
        cases.push(case(
            "brand.groups.example",
            &name,
            Some(Some("ana@example.com")),
            vec![Some("ana@example.com")],
        ));
    }
    cases
        .into_iter()
        .map(|case| {
            let list = mailing_list(case.id, &case.name, None);
            let deciding = case.deciding.map(poster);
            let posted: Vec<Message> = case.posted.iter().map(|from| poster(*from)).collect();
            let listed: Vec<&Message> = posted.iter().collect();
            json!({
                "id": case.id,
                "name": case.name,
                "deciding": case.deciding.map(|from| json!({"from": from})),
                "posted_from": case.posted,
                "title": list_title(&list, deciding.as_ref(), &listed),
            })
        })
        .collect()
}

fn posted(id: &str, from: &str, minute: u32, name: &str, list_id: &str) -> Message {
    let mut message = message(id, &[], from, minute);
    message.mailing_list = Some(mailing_list(
        list_id,
        name,
        Some(&format!("list@{list_id}")),
    ));
    message
}

fn sent(mut message: Message) -> Message {
    message.mailbox = "INBOX.Sent".into();
    message.in_sent = true;
    message
}

fn list_conversations() -> Value {
    let hiking = |message: Message| {
        let mut message = message;
        message.mailing_list = Some(mailing_list(
            "hiking.example.org",
            "Hiking Club",
            Some("hiking@example.org"),
        ));
        message
    };
    let to_list = |mut message: Message, list: &str| {
        message.to = vec![person(list)];
        message
    };
    let mut scenes: Vec<(&str, Vec<Message>)> = Vec::new();
    let mut mine = to_list(message("c", &["a"], ME, 3), "hiking@example.org");
    mine.mailbox = "INBOX.Sent".into();
    scenes.push((
        "a mailing list reads as one conversation named for the list",
        vec![
            to_list(
                hiking(message("a", &[], "ana@example.com", 1)),
                "hiking@example.org",
            ),
            to_list(
                hiking(message("b", &[], "ben@example.com", 2)),
                "hiking@example.org",
            ),
            mine,
        ],
    ));
    for (from, name, id) in [
        (
            "alerts@mail.evil.example",
            "DocuSign",
            "alerts.evil.example",
        ),
        ("alerts@evil.example", "DocuSign", "docusign.com"),
        ("alerts@xn--bcher-kva.example", "DocuSign", "docusign.com"),
        ("news@docusign.com", "DocuSign", "news.docusign.com"),
        (
            "news@xn--bcher-kva.example",
            "news.xn--bcher-kva.example",
            "news.xn--bcher-kva.example",
        ),
    ] {
        let mut message = message("a", &[], from, 1);
        message.mailing_list = Some(mailing_list(id, name, None));
        scenes.push(("one post to a list", vec![message]));
    }
    let delivered = Message {
        mailbox: "INBOX".into(),
        in_sent: false,
        ..posted("b", ME, 2, "Outlook Users", "outlook.groups.example")
    };
    scenes.push((
        "a brand-named list is judged by its newest poster other than the user",
        vec![
            posted(
                "a",
                "ana@contoso.example",
                1,
                "Outlook Users",
                "outlook.groups.example",
            ),
            sent(to_list(
                message("b", &[], ME, 2),
                "list@outlook.groups.example",
            )),
            delivered,
        ],
    ));
    scenes.push((
        "a brand-named list keeps its name once the brand posted to it",
        vec![
            posted(
                "a",
                "news@microsoft.com",
                1,
                "Outlook Users",
                "outlook.groups.example",
            ),
            posted(
                "b",
                "ana@gmail.com",
                2,
                "Outlook Users",
                "outlook.groups.example",
            ),
        ],
    ));
    let deal = |id: &str, from: &str, minute: u32| {
        posted(id, from, minute, "Microsoft PayPal", "deals.groups.example")
    };
    scenes.push((
        "a list naming two brands, one posted",
        vec![
            deal("a", "news@microsoft.com", 1),
            deal("b", "ana@gmail.com", 2),
        ],
    ));
    scenes.push((
        "a list naming two brands, both posted",
        vec![
            deal("a", "news@microsoft.com", 1),
            deal("b", "service@paypal.com", 2),
            deal("c", "ana@gmail.com", 3),
        ],
    ));
    scenes.push((
        "a list naming two brands, only they posted",
        vec![
            deal("a", "news@microsoft.com", 1),
            deal("b", "service@paypal.com", 2),
        ],
    ));
    let mut anonymous = posted("a", "x@evil.example", 1, "PayPal", "x.evil.example");
    anonymous.from = None;
    scenes.push(("a named list whose sender is unknown", vec![anonymous]));
    let copy = sent(to_list(message("a", &[], ME, 1), "hiking@example.org"));
    let delivered = Message {
        mailbox: "INBOX".into(),
        in_sent: false,
        ..hiking(copy.clone())
    };
    scenes.push((
        "the user's Sent copy is the one shown",
        vec![
            to_list(
                hiking(message("z", &[], "ana@example.com", 0)),
                "hiking@example.org",
            ),
            copy,
            delivered,
        ],
    ));
    let only_mine = Message {
        mailbox: "INBOX".into(),
        in_sent: false,
        ..posted("a", ME, 1, "PayPal", "x.evil.example")
    };
    scenes.push((
        "the user's post delivered without a Sent copy",
        vec![only_mine],
    ));
    let mut sent_mine = posted("a", ME, 1, "PayPal", "x.evil.example");
    sent_mine.in_sent = true;
    scenes.push(("the user's post with its Sent copy", vec![sent_mine]));
    let lunch = sent(to_list(message("a", &[], ME, 1), "bob@example.com"));
    let forged = Message {
        mailbox: "INBOX".into(),
        in_sent: false,
        mailing_list: Some(mailing_list(
            "evil.example",
            "PayPal Security",
            Some("evil@example.net"),
        )),
        ..lunch.clone()
    };
    scenes.push((
        "a forged copy of the user's message names a list it was not sent to",
        vec![lunch, forged],
    ));
    let hiking_list = mailing_list(
        "hiking.lists.example.org",
        "Hiking Club",
        Some("hiking@lists.example.org"),
    );
    let earlier = Message {
        mailing_list: Some(hiking_list.clone()),
        ..to_list(
            message("z", &[], "ana@example.com", 0),
            "hiking@lists.example.org",
        )
    };
    let post = sent(to_list(
        message("a", &[], ME, 1),
        "hiking@lists.example.org",
    ));
    let delivered = Message {
        mailbox: "INBOX".into(),
        in_sent: false,
        mailing_list: Some(hiking_list),
        ..post.clone()
    };
    scenes.push((
        "the user's post to a list once the list's copy arrives",
        vec![earlier.clone(), post.clone(), delivered],
    ));
    let renamed = Message {
        mailbox: "INBOX".into(),
        in_sent: false,
        mailing_list: Some(mailing_list(
            "hiking.lists.example.org",
            "PayPal Security",
            Some("evil@example.net"),
        )),
        ..post.clone()
    };
    scenes.push((
        "a forged copy of the user's post reuses the list's id",
        vec![earlier.clone(), post.clone(), renamed],
    ));
    scenes.push((
        "the user's post to a list once the list's copy is removed",
        vec![earlier.clone(), post],
    ));
    let mut cc_bob = sent(to_list(
        message("a", &[], ME, 1),
        "hiking@lists.example.org",
    ));
    cc_bob.cc = vec![person("bob@example.com")];
    let bob_list = Message {
        mailbox: "INBOX".into(),
        in_sent: false,
        mailing_list: Some(mailing_list(
            "hiking.lists.example.org",
            "PayPal Security",
            Some("bob@example.com"),
        )),
        ..cc_bob.clone()
    };
    let bob_list_from_bob = Message {
        from: Some(person("bob@example.com")),
        ..bob_list.clone()
    };
    scenes.push((
        "a forged copy of the user's post names someone the user copied as the list's address",
        vec![earlier.clone(), cc_bob.clone(), bob_list],
    ));
    scenes.push((
        "a forged copy of the user's post from someone the user copied names them as the list's address",
        vec![earlier.clone(), cc_bob, bob_list_from_bob],
    ));
    let unposted = sent(to_list(
        message("a", &[], ME, 1),
        "hiking@lists.example.org",
    ));
    let unposted_delivered = Message {
        mailbox: "INBOX".into(),
        in_sent: false,
        mailing_list: Some(mailing_list(
            "hiking.lists.example.org",
            "Hiking Club",
            None,
        )),
        ..unposted.clone()
    };
    let unposted_earlier = Message {
        mailing_list: Some(mailing_list(
            "hiking.lists.example.org",
            "Hiking Club",
            None,
        )),
        ..earlier.clone()
    };
    scenes.push((
        "the user's post to a list with no posting address",
        vec![unposted.clone(), unposted_delivered.clone()],
    ));
    scenes.push((
        "the user's post to a list with no posting address, after another member's post",
        vec![unposted_earlier, unposted, unposted_delivered],
    ));
    let mut by_cc = sent(to_list(message("a", &[], ME, 1), "bob@example.com"));
    by_cc.cc = vec![person("Hiking@Lists.Example.org")];
    let by_cc_delivered = Message {
        mailbox: "INBOX".into(),
        in_sent: false,
        mailing_list: Some(mailing_list(
            "hiking.lists.example.org",
            "Hiking Club",
            Some("hiking@lists.example.org"),
        )),
        ..by_cc.clone()
    };
    scenes.push((
        "the user's post to a list by Cc in another case",
        vec![earlier.clone(), by_cc, by_cc_delivered],
    ));
    let to_bob = sent(to_list(message("a", &[], ME, 1), "bob@example.com"));
    let names_bob = Message {
        mailbox: "INBOX".into(),
        in_sent: false,
        mailing_list: Some(mailing_list(
            "hiking.lists.example.org",
            "Hiking Club",
            Some("bob@example.com"),
        )),
        ..to_bob.clone()
    };
    scenes.push((
        "a forged copy names the user's recipient as a list's posting address",
        vec![earlier.clone(), to_bob, names_bob.clone()],
    ));
    let mut list_and_bob = sent(to_list(
        message("a", &[], ME, 1),
        "hiking@lists.example.org",
    ));
    list_and_bob.cc = vec![person("bob@example.com")];
    let private = sent(to_list(message("p", &[], ME, 5), "bob@example.com"));
    scenes.push((
        "the user's private mail to someone a forged copy names as the list's address",
        vec![
            earlier.clone(),
            list_and_bob.clone(),
            Message {
                to: list_and_bob.to.clone(),
                cc: list_and_bob.cc.clone(),
                ..names_bob
            },
            private,
        ],
    ));
    let alone = sent(to_list(
        message("a", &[], ME, 1),
        "hiking@lists.example.org",
    ));
    let alone_delivered = Message {
        mailbox: "INBOX".into(),
        in_sent: false,
        mailing_list: Some(mailing_list(
            "hiking.lists.example.org",
            "Hiking Club",
            Some("hiking@lists.example.org"),
        )),
        ..alone.clone()
    };
    scenes.push((
        "the user's post with nothing else from the list held",
        vec![alone, alone_delivered],
    ));
    let named_by = |post: &str| Message {
        subject: "join".into(),
        mailing_list: Some(mailing_list("evil.example", "Evil", Some(post))),
        ..message("e", &[], "evil@example.net", 2)
    };
    let mut held_people: HashMap<&str, Vec<&str>> = HashMap::new();
    let written_by_bob = Message {
        subject: "hello".into(),
        ..message("h", &[], "Bob@Example.com", 1)
    };
    scenes.push((
        "a list cannot claim someone who has written to the user",
        vec![
            written_by_bob,
            named_by("bob@example.com"),
            sent(to_list(message("s", &[], ME, 3), "bob@example.com")),
        ],
    ));
    scenes.push((
        "a list cannot claim someone the user knows",
        vec![
            named_by("carol@example.com"),
            sent(to_list(message("s", &[], ME, 3), "carol@example.com")),
        ],
    ));
    held_people.insert(
        "a list cannot claim someone the user knows",
        vec!["carol@example.com"],
    );
    scenes.push((
        "a real list still collects the user's posts",
        vec![
            earlier.clone(),
            sent(to_list(
                message("s", &[], ME, 3),
                "hiking@lists.example.org",
            )),
        ],
    ));
    scenes.push((
        "a list whose address wrote plainly keeps its mail but not the user's posts",
        vec![
            earlier.clone(),
            sent(to_list(
                message("s", &[], ME, 3),
                "hiking@lists.example.org",
            )),
            Message {
                subject: "moderation".into(),
                ..message("n", &[], "hiking@lists.example.org", 4)
            },
        ],
    ));
    scenes
        .into_iter()
        .map(|(name, messages)| {
            let inputs: Vec<Value> = messages.iter().map(describe).collect();
            let people: HashSet<String> = held_people
                .get(name)
                .into_iter()
                .flatten()
                .map(|address| address.to_string())
                .collect();
            let found = thread(messages, &account(), &people);
            json!({
                "name": name,
                "account": ME,
                "messages": inputs,
                "people": held_people.get(name).cloned().unwrap_or_default(),
                "titles": found
                    .iter()
                    .filter(|conversation| conversation.list.is_some())
                    .map(|conversation| conversation.title.clone())
                    .collect::<Vec<_>>(),
                "lists": found
                    .iter()
                    .filter_map(|conversation| {
                        let list = conversation.list.as_ref()?;
                        Some(json!({
                            "title": conversation.title,
                            "post": list.post,
                            "messages": conversation.messages.len(),
                        }))
                    })
                    .collect::<Vec<_>>(),
            })
        })
        .collect()
}

fn attachment_name_inputs() -> Vec<(String, String)> {
    let extensions = [
        PROGRAM_EXTENSIONS.iter().map(|(key, _)| *key).collect(),
        WEB_EXTENSIONS.to_vec(),
        MACRO_EXTENSIONS.to_vec(),
        COMMAND_EXTENSIONS.to_vec(),
        ARCHIVE_EXTENSIONS.to_vec(),
        EMAIL_EXTENSIONS.to_vec(),
    ]
    .concat();
    let types = [
        PROGRAM_TYPES.iter().map(|(key, _)| *key).collect(),
        WEB_TYPES.to_vec(),
        ARCHIVE_TYPES.to_vec(),
        EMAIL_TYPES.to_vec(),
    ]
    .concat();
    let named = |name: &str, mime: &str| (name.to_string(), mime.to_string());
    let mut inputs: Vec<(String, String)> = extensions
        .iter()
        .map(|extension| named(&format!("x.{extension}"), ""))
        .chain(types.iter().map(|mime| named("", mime)))
        .collect();
    inputs.extend(
        [
            ("setup.exe", ""),
            ("run.sh", ""),
            ("launch.desktop", ""),
            ("profile.mobileconfig", ""),
            ("x.msc", ""),
            ("SETUP.EXE", ""),
            ("Setup.ExE", ""),
            ("invoice.pdf", "application/x-msdownload"),
            ("invoice.pdf", "Application/X-MSDownload; name=x"),
            ("invoice.pdf", " application/x-msdownload ;charset=utf-8"),
            ("setup.exe", "application/pdf"),
            ("invoice\u{202E}fdp.exe", ""),
            ("report.exe. ", ""),
            ("report.e\u{200B}xe", ""),
            ("report.exe...", ""),
            ("README", ""),
            ("", ""),
            (".exe", ""),
            ("a.", ""),
            ("a.\u{17F}cr", ""),
            ("b.p\u{131}f", ""),
            ("invoice.vb\u{17F}", ""),
            ("photo.j\u{E9}pg", ""),
            ("a.cla\u{1DF95}", ""),
            ("a.\u{17F}h", ""),
            ("a.\u{131}ns", ""),
            ("a.\u{212A}sh", ""),
            ("a.\u{DF}", ""),
            ("invoice.pdf.exe", ""),
            ("photo.JPG.scr", ""),
            ("notes.txt.js", ""),
            ("jquery.min.js", ""),
            ("setup.v2.exe", ""),
            ("run.bat\t", ""),
            ("invoice.js\u{A0}", ""),
            ("x.vbs\n", ""),
            ("y.hta\u{2028}", ""),
            ("z.cmd\u{3000}", ""),
            ("w.ps1\u{85}", ""),
            ("v.exe\r\n. \t", ""),
            ("x.exe:foo.pdf", ""),
            ("report.pdf:x.exe", ""),
            ("a<b>c\"d|e?f*g.scr", ""),
            ("line\u{1}feed\u{1f}.js", ""),
            ("photo\u{202E}gpj.scr", ""),
            ("CON", ""),
            ("nul.txt", ""),
            ("com1.tar.gz", ""),
            ("LPT\u{b9}.pdf", ""),
            ("Aux .doc", ""),
            ("CONIN$", ""),
            ("COM0", ""),
            ("lpt0.txt", ""),
            ("a.pst", ""),
            ("a.ops", ""),
            ("...", ""),
            (" . ", ""),
            ("\u{202E}", ""),
            ("report.pdf.exe. . ", ""),
            ("../setup.exe", ""),
            ("..\\..\\evil.bat", ""),
            ("notes.\t\u{202E}", ""),
            ("logo.svgz", ""),
            ("page.xht", ""),
            ("invoice.pdf      .exe", ""),
            ("invoice.pdf   .exe", ""),
            ("invoice.pdf.txt", ""),
            ("report.final.pdf", ""),
            ("my letter.pdf", ""),
            ("my  letter.pdf", ""),
            ("tab\there.pdf", ""),
            ("trailing space.pdf ", ""),
            ("x.bin", "application/zip"),
            ("x", "text/html"),
            ("x", "message/rfc822"),
            ("fwd.eml", ""),
            ("plan.docm", ""),
            ("old.doc", ""),
            ("sheet.fods", ""),
            ("photos.zip", ""),
            ("box.slpc", ""),
            ("page.html", ""),
            ("notes.mht", ""),
            ("logo.svg", ""),
            ("report.pdf", "application/pdf"),
            ("letter.docx", ""),
            ("letter.odt", ""),
            ("photo.jpg", "image/jpeg"),
        ]
        .map(|(name, mime)| named(name, mime)),
    );
    for name in [
        format!("{}.exe.pdf", "A".repeat(251)),
        format!("{}.exe", "\u{1F600}".repeat(100)),
        format!("{}.pdf", "\u{65E5}".repeat(120)),
        format!("x.{}", "b".repeat(300)),
    ] {
        inputs.push(named(&name, ""));
    }
    inputs
}

fn attachments_by_name() -> Value {
    attachment_name_inputs()
        .iter()
        .map(|(name, mime)| {
            let verdict = by_name(name, mime);
            json!({
                "name": name,
                "mime": mime,
                "group": attachment_group(verdict.group),
                "reason": attachment_reason(verdict.reason),
                "misleading": misleading(name),
                "text": verdict.text(),
                "disk_name": disk_name(name),
                "real_extension": real_extension(name),
                "hidden_type": hidden_type(name),
                "shown_name": shown_name(name),
            })
        })
        .collect()
}

const ENCRYPTED_FLAG: u16 = 1;
const UTF8_FLAG: u16 = 1 << 11;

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
        directory.extend_from_slice(&directory_record(name, *flags, offset));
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

fn directory_record(name: &str, flags: u16, offset: u32) -> Vec<u8> {
    let mut record = b"PK\x01\x02\x14\x00\x14\x00".to_vec();
    record.extend_from_slice(&flags.to_le_bytes());
    record.extend_from_slice(&[0; 18]);
    record.extend_from_slice(&(name.len() as u16).to_le_bytes());
    record.extend_from_slice(&[0; 12]);
    record.extend_from_slice(&offset.to_le_bytes());
    record.extend_from_slice(name.as_bytes());
    record
}

fn zip(entries: &[(&str, u16)]) -> Vec<u8> {
    zip_after(b"", entries)
}

fn unicode_path(version: u8, name: &str) -> Vec<u8> {
    let mut field = vec![0x75, 0x70];
    field.extend_from_slice(&(5 + name.len() as u16).to_le_bytes());
    field.push(version);
    field.extend_from_slice(&[0; 4]);
    field.extend_from_slice(name.as_bytes());
    field
}

fn with_extras(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut directory = Vec::new();
    for (name, extra) in entries {
        let offset = bytes.len() as u32;
        bytes.extend_from_slice(b"PK\x03\x04\x14\x00\x00\x00");
        bytes.extend_from_slice(&[0; 18]);
        bytes.extend_from_slice(&(name.len() as u16).to_le_bytes());
        bytes.extend_from_slice(&[0, 0]);
        bytes.extend_from_slice(name.as_bytes());
        let mut record = directory_record(name, 0, offset);
        let at = record.len() - name.len() - 16;
        record[at..at + 2].copy_from_slice(&(extra.len() as u16).to_le_bytes());
        record.extend_from_slice(extra);
        directory.extend_from_slice(&record);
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

fn listed(names: &[&str]) -> Vec<u8> {
    let entries: Vec<(&str, u16)> = names.iter().map(|name| (*name, 0)).collect();
    zip(&entries)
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

fn directory_only(count: usize) -> Vec<u8> {
    let directory: Vec<u8> = (0..count)
        .flat_map(|_| directory_record("a", 0, 0))
        .collect();
    let mut bytes = directory.clone();
    bytes.extend_from_slice(&end_record(count as u16, directory.len() as u32, 0));
    bytes
}

fn commented(declared: u16, written: usize) -> Vec<u8> {
    let mut bytes = zip(&[("a.txt", 0)]);
    let at = bytes.len() - 2;
    bytes[at..].copy_from_slice(&declared.to_le_bytes());
    bytes.resize(bytes.len() + written, 0);
    bytes
}

fn hostile_zips() -> Vec<(&'static str, Vec<u8>)> {
    let good = zip(&[("a.txt", 0)]);
    let end = good.len() - 22;
    let size = (end - 35) as u32;

    let mut many = good.clone();
    many[end + 8..end + 12].copy_from_slice(&[0x60, 0xEA, 0x60, 0xEA]);

    let mut long_name = good.clone();
    let record = end - (46 + 5);
    long_name[record + 28..record + 30].copy_from_slice(&[0xFF, 0xFF]);

    let mut past_end = good[..end].to_vec();
    past_end.extend_from_slice(&end_record(1, size, 0x7FFF_FFF0));

    let mut zip64 = good[..end].to_vec();
    zip64.extend_from_slice(&end_record(0xFFFF, 0xFFFF_FFFF, 0xFFFF_FFFF));

    let mut locator = good[..end].to_vec();
    locator.extend_from_slice(b"PK\x06\x07");
    locator.extend_from_slice(&[0; 16]);
    locator.extend_from_slice(&end_record(1, size, (end - 51) as u32));

    let over = format!("{}.txt", "a".repeat(LONGEST_NAME - 3));
    let at_limit = format!("{}.txt", "a".repeat(LONGEST_NAME - 4));

    vec![
        ("huge entry count", many),
        ("name length 65535", long_name),
        ("directory offset past the end", past_end),
        ("zip64 end record", zip64),
        ("zip64 locator before the end record", locator),
        ("truncated by five bytes", good[..good.len() - 5].to_vec()),
        ("cut after the directory", good[..end + 4].to_vec()),
        ("local header only", b"PK\x03\x04".to_vec()),
        (
            "comment reaching the farthest end record",
            commented(65_535, 65_535),
        ),
        (
            "comment one byte past the farthest end record",
            commented(65_535, 65_536),
        ),
        ("name of 1025 bytes", zip(&[(&over, 0)])),
        ("name of 1024 bytes", zip(&[(&at_limit, 0)])),
        ("10000 entries", directory_only(MOST_ENTRIES)),
        ("10001 entries", directory_only(MOST_ENTRIES + 1)),
    ]
}

fn attachment_byte_inputs() -> Vec<(String, String, String, Vec<u8>)> {
    let docx = ["[Content_Types].xml", "_rels/.rels", "word/document.xml"];
    let docm = [docx.as_slice(), &["word/vbaProject.bin"]].concat();
    let odt = ["mimetype", "content.xml", "Pictures/logo.svg"];
    let with_basic = [odt.as_slice(), &["Basic/Standard/Module1.xml"]].concat();
    let macro_parts = [
        ("[Content_Types].xml", 0),
        ("word/document.xml", 0),
        ("word/vbaProject.bin", 0),
    ];
    let odt_parts = [
        ("mimetype", 0),
        ("content.xml", 0),
        ("Basic/Module1.xml", 0),
    ];
    let mut program = b"MZ\x90\x00".to_vec();
    program.extend_from_slice(&zip(&[("a.txt", 0)]));
    let mut ole_prefixed = COMPOUND_FILE.to_vec();
    ole_prefixed.extend_from_slice(&[0, 0]);

    let mut inputs: Vec<(String, String, String, Vec<u8>)> = Vec::new();
    let mut add = |label: &str, name: &str, mime: &str, bytes: Vec<u8>| {
        inputs.push((label.to_string(), name.to_string(), mime.to_string(), bytes));
    };

    for (label, bytes) in [
        ("MZ", b"MZ\x90\x00\x03".to_vec()),
        ("ELF", b"\x7FELF\x02\x01".to_vec()),
        ("Mach-O 32", b"\xFE\xED\xFA\xCE\x00".to_vec()),
        ("Mach-O 64", b"\xFE\xED\xFA\xCF\x00".to_vec()),
        ("Mach-O 32 reversed", b"\xCE\xFA\xED\xFE\x07".to_vec()),
        ("Mach-O 64 reversed", b"\xCF\xFA\xED\xFE\x07".to_vec()),
        ("universal", b"\xCA\xFE\xBA\xBE\x00".to_vec()),
        ("universal 64", b"\xCA\xFE\xBA\xBF\x00".to_vec()),
        ("shebang", b"#!/bin/sh\necho".to_vec()),
        (
            "Windows shortcut",
            b"\x4C\x00\x00\x00\x01\x14\x02\x00\x00".to_vec(),
        ),
        ("desktop entry", b"[Desktop Entry]\nExec=x".to_vec()),
        (
            "desktop entry after whitespace",
            b" \r\n[Desktop Entry]\nExec=x".to_vec(),
        ),
        ("desktop entry in other case", b"[desktop entry]\n".to_vec()),
        (
            "desktop entry after a byte order mark",
            b"\xEF\xBB\xBF[Desktop Entry]\n".to_vec(),
        ),
        (
            "desktop entry after a byte order mark and a blank line",
            b"\xEF\xBB\xBF\n[Desktop Entry]\n".to_vec(),
        ),
        ("desktop entry after a tab", b"\t[Desktop Entry]\n".to_vec()),
        (
            "desktop entry after a line feed",
            b"\n[Desktop Entry]\n".to_vec(),
        ),
        (
            "desktop entry after a form feed",
            b"\x0C[Desktop Entry]\n".to_vec(),
        ),
        (
            "desktop entry after a carriage return",
            b"\r[Desktop Entry]\n".to_vec(),
        ),
        (
            "desktop entry after a vertical tab",
            b"\x0B[Desktop Entry]\n".to_vec(),
        ),
        (
            "desktop entry after a no-break space",
            b"\xC2\xA0[Desktop Entry]\n".to_vec(),
        ),
        ("html after a tab", b"\t<html>".to_vec()),
        ("html after a form feed", b"\x0C<html>".to_vec()),
        ("html after a vertical tab", b"\x0B<html>".to_vec()),
        ("html in mixed case", b"<!DocType HTML>".to_vec()),
        (
            "html after a byte order mark and whitespace",
            b"\xEF\xBB\xBF \n<html>".to_vec(),
        ),
        ("doctype", b"<!DOCTYPE html><p>".to_vec()),
        ("html after whitespace", b"  \n<HTML><body>".to_vec()),
        (
            "html after a byte order mark",
            b"\xEF\xBB\xBF<html>".to_vec(),
        ),
        ("html cut short", b"<htm".to_vec()),
        ("div", b"<div onclick=x>Invoice</div>".to_vec()),
        ("title in upper case", b"<TITLE>Invoice</TITLE>".to_vec()),
        (
            "script after a byte order mark",
            b"\xEF\xBB\xBF \r\n<script>x()</script>".to_vec(),
        ),
        ("link", b"<a href=x>here</a>".to_vec()),
        ("paragraph", b"<p>Hello".to_vec()),
        ("comment", b"<!-- saved page -->".to_vec()),
        ("abbr is not a link", b"<abbr>".to_vec()),
        ("xml declaration", b"<?xml version=\"1.0\"?>".to_vec()),
        ("PDF", b"%PDF-1.7\n".to_vec()),
        ("OLE", b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1\x00".to_vec()),
        ("OLE prefix only", ole_prefixed.clone()),
        ("empty", Vec::new()),
        ("one byte", b"M".to_vec()),
    ] {
        add(label, "invoice.pdf", "application/pdf", bytes);
    }

    for name in ["letter.docx", "report.pdf"] {
        add("OLE under another name", name, "", ole_prefixed.clone());
    }
    add("OLE as an email", "fwd.msg", "", ole_prefixed.clone());
    add("OLE as an installer", "setup.msi", "", ole_prefixed.clone());
    add(
        "PDF bytes under a program name",
        "setup.exe",
        "",
        b"%PDF-1.7".to_vec(),
    );
    add("empty under a macro name", "plan.docm", "", Vec::new());

    add(
        "zip with a text file",
        "invoice.pdf",
        "",
        listed(&["a.txt"]),
    );
    add(
        "zip with a program",
        "photos.zip",
        "",
        listed(&["photo.jpg", "setup.exe"]),
    );
    add(
        "zip with a program in a folder",
        "photos.zip",
        "",
        listed(&["docs/readme.txt", "bin\\setup.exe"]),
    );
    add(
        "slpc with a script",
        "box.slpc",
        "",
        listed(&["slipcase.flyleaf.toml", "run.js"]),
    );
    add(
        "zip with an app bundle",
        "photos.zip",
        "",
        listed(&["Viewer.app/", "Viewer.app/Contents/Info.plist"]),
    );
    add(
        "zip with a nested zip",
        "photos.zip",
        "",
        listed(&["inner.zip"]),
    );
    add(
        "zip with a nested email",
        "photos.zip",
        "",
        listed(&["inner.eml"]),
    );
    add(
        "zip with a macro document",
        "photos.zip",
        "",
        listed(&["plan.docm"]),
    );
    add(
        "zip under a mime type",
        "x.bin",
        "application/zip",
        listed(&["a.txt"]),
    );
    add(
        "encrypted entry",
        "data.bin",
        "",
        zip(&[("a.txt", 0), ("b.txt", ENCRYPTED_FLAG)]),
    );
    add(
        "encrypted entry in a zip",
        "photos.zip",
        "",
        zip(&[("a.txt", 0), ("b.txt", ENCRYPTED_FLAG)]),
    );
    add(
        "encrypted program",
        "photos.zip",
        "",
        zip(&[("setup.exe", ENCRYPTED_FLAG)]),
    );
    add("docx", "letter.docx", "", listed(&docx));
    add("docx with macros", "letter.docx", "", listed(&docm));
    add("docm with macros", "plan.docm", "", listed(&docm));
    add(
        "renamed zip as docx",
        "letter.docx",
        "",
        listed(&["word/document.xml"]),
    );
    add("odt", "letter.odt", "", listed(&odt));
    add("odt with Basic", "letter.odt", "", listed(&with_basic));
    add(
        "odt with scripts",
        "letter.odt",
        "",
        listed(&["mimetype", "Scripts/python/a.py"]),
    );
    add(
        "odt with Basic in other case",
        "letter.odt",
        "",
        listed(&["mimetype", "BASIC/Module1.xml"]),
    );
    add(
        "renamed zip as odt",
        "letter.odt",
        "",
        listed(&["content.xml", "styles.xml"]),
    );
    add(
        "docx with vbaProject in other case",
        "letter.docx",
        "",
        listed(&["[content_types].xml", "word/VBAPROJECT.BIN"]),
    );
    add(
        "docx with a linked query",
        "letter.docx",
        "",
        listed(&["[Content_Types].xml", "word/document.xml", "data.iqy"]),
    );
    add(
        "docx with a program",
        "letter.docx",
        "",
        listed(&["[Content_Types].xml", "word/document.xml", "setup.exe"]),
    );
    add(
        "vbaProject at the root",
        "letter.docx",
        "",
        listed(&["[Content_Types].xml", "vbaProject.bin"]),
    );
    add(
        "vbaProject under a backslash path",
        "letter.docx",
        "",
        listed(&["[Content_Types].xml", "word\\vbaProject.bin"]),
    );
    add(
        "vbaProject as the end of a longer name",
        "letter.docx",
        "",
        listed(&["[Content_Types].xml", "word/notvbaProject.bin"]),
    );
    add(
        "odt with SCRIPTS in other case",
        "letter.odt",
        "",
        listed(&["mimetype", "SCRIPTS/a.txt"]),
    );
    add(
        "odt with Basic not at the start",
        "letter.odt",
        "",
        listed(&["mimetype", "x/Basic/Module1.xml"]),
    );
    add(
        "Content_Types in other case",
        "letter.docx",
        "",
        listed(&["[CONTENT_TYPES].XML", "word/vbaProject.bin"]),
    );
    add(
        "mimetype in other case",
        "letter.odt",
        "",
        listed(&["MIMETYPE", "Basic/a.xml"]),
    );
    add(
        "odt with Basic under a backslash",
        "letter.odt",
        "",
        listed(&["mimetype", "Basic\\Standard\\Module1.xml"]),
    );
    add(
        "odt with Scripts under a backslash",
        "letter.odt",
        "",
        listed(&["mimetype", "Scripts\\python\\parcel.xml"]),
    );
    add(
        "unicode path naming a program",
        "photos.zip",
        "",
        with_extras(&[("photo.jpg", &unicode_path(1, "docs/photo.exe"))]),
    );
    add(
        "unicode path after another extra field",
        "photos.zip",
        "",
        with_extras(&[(
            "photo.jpg",
            &[
                &[0x0A, 0x00, 0x02, 0x00, 0x00, 0x00][..],
                &unicode_path(1, "photo.exe"),
            ]
            .concat(),
        )]),
    );
    add(
        "unicode path naming macros",
        "letter.docx",
        "",
        with_extras(&[
            ("[Content_Types].xml", &[]),
            ("word/document.xml", &unicode_path(1, "word/vbaProject.bin")),
        ]),
    );
    add(
        "unicode path of another version",
        "photos.zip",
        "",
        with_extras(&[("photo.jpg", &unicode_path(2, "photo.exe"))]),
    );
    add(
        "unicode path cut short",
        "photos.zip",
        "",
        with_extras(&[("photo.jpg", &unicode_path(1, "photo.exe")[..12])]),
    );
    add(
        "unicode path over the name limit",
        "photos.zip",
        "",
        with_extras(&[("photo.jpg", &unicode_path(1, &"a".repeat(LONGEST_NAME + 1)))]),
    );
    for (label, flags) in [
        ("entry name with a soft hyphen read as Latin-1", 0),
        ("entry name with a soft hyphen flagged UTF-8", UTF8_FLAG),
    ] {
        add(label, "photos.zip", "", {
            let mut bytes = zip(&[("run.exeX", flags)]);
            for at in bytes
                .windows(8)
                .enumerate()
                .filter(|(_, w)| *w == b"run.exeX")
                .map(|(at, _)| at)
                .collect::<Vec<_>>()
            {
                bytes[at + 7] = 0xAD;
            }
            bytes
        });
    }
    add(
        "zip after junk with macros",
        "letter.docx",
        "",
        zip_after(b"junk", &macro_parts),
    );
    add(
        "zip after junk with Basic",
        "letter.odt",
        "",
        zip_after(b"junk", &odt_parts),
    );
    add(
        "zip after junk with offsets from the file start",
        "letter.docx",
        "",
        {
            let mut bytes = b"junk".to_vec();
            bytes.extend_from_slice(&zip(&macro_parts));
            bytes
        },
    );
    add("program in front of a zip", "invoice.pdf", "", program);
    add(
        "utf8 entry name",
        "photos.zip",
        "",
        zip(&[("caf\u{e9}.txt", UTF8_FLAG)]),
    );
    add(
        "utf8 flagged program name",
        "photos.zip",
        "",
        zip(&[("\u{e9}/setup.exe", UTF8_FLAG)]),
    );
    add("latin1 entry name", "photos.zip", "", {
        let mut bytes = zip(&[("cafX.exe", 0)]);
        let at = bytes
            .windows(8)
            .rposition(|w| w == b"cafX.exe")
            .expect("the name is there");
        bytes[at + 3] = 0xE9;
        bytes
    });
    add(
        "entry named only by a program's extension",
        "photos.zip",
        "",
        listed(&[".exe"]),
    );
    add(
        "entry in a folder named only by a shortcut's extension",
        "photos.zip",
        "",
        listed(&["docs/.lnk"]),
    );
    add(
        "entry named with a hidden character",
        "photos.zip",
        "",
        listed(&["setup\u{202E}fdp.exe"]),
    );

    for (label, bytes) in hostile_zips() {
        if bytes.len() < 100_000 {
            add(label, "data.bin", "", bytes.clone());
        }
        add(label, "photos.zip", "application/zip", bytes);
    }
    inputs
}

fn attachments_by_bytes() -> Value {
    attachment_byte_inputs()
        .iter()
        .map(|(label, name, mime, bytes)| {
            let verdict = by_bytes(name, mime, bytes);
            json!({
                "label": label,
                "name": name,
                "mime": mime,
                "bytes": STANDARD.encode(bytes),
                "group": attachment_group(verdict.group),
                "reason": attachment_reason(verdict.reason),
                "inside": verdict.inside,
                "text": verdict.text(),
            })
        })
        .collect()
}

fn junk_facts(text: &str) -> Facts {
    Facts {
        from: None,
        reply_to: None,
        subject: String::new(),
        text: text.to_string(),
        html: false,
        list: false,
        attachment_groups: Vec::new(),
        spam_flag: false,
        spam_score: None,
    }
}

fn junk_table_lines() -> Vec<String> {
    ENTITIES
        .iter()
        .map(|(name, character)| format!("{name} {:04X}", *character as u32))
        .collect()
}

fn junk_text_inputs() -> Vec<(bool, String)> {
    let page = |html: &str| (true, html.to_string());
    let cap = TEXT_CAP;
    let mut inputs = vec![
        (
            false,
            "plain <b>stays</b> &amp; stays http://plain.example/".to_string(),
        ),
        (false, String::new()),
        page(""),
        page("<p>Hello <b>world</b></p>"),
        page("<div><p>nested <span>tags <em>deep</em></span></p></div>"),
        page("<DIV>Upper <B>case</B></DIV>"),
        page("plain < not a tag 1<2 and a<b"),
        page("a<>b </> c <3 d <-e"),
        page("a<"),
        page("<a"),
        page("</p>x"),
        page("<p"),
        page("<br/>a<br />b<br>c"),
        page("before<!-- unclosed comment <p>after</p>"),
        page("a<!-- c -->b<!-- d --><p>c</p>"),
        page("<!-- --!> still comment --> after"),
        page("<!---->empty comment"),
        page("<!DOCTYPE html><html><head><title>T</title></head><body>x</body></html>"),
        page("<?xml version=\"1.0\"?><p>x</p>"),
        page("<!doctype html"),
        page("<script>var x = '<p>evil</p>';</script>visible"),
        page("<SCRIPT>evil()</SCRIPT >ok"),
        page("<style>p { color: red }</style>text<style>q{}</STYLE>more"),
        page("<script>never closed <p>gone</p>"),
        page("<script></script>x<script src=\"http://s.example/a.js\"></script>y"),
        page("<scripted>word</scripted> <styles>other</styles>"),
        page("<script>a</scrip>b</script>c"),
        page("<p class=\"a>b\">q</p>"),
        page("<p class='a>b'>q</p>"),
        page("<a title=x \"y>z\">w</a>"),
        page("<a title=x 'y>z'>w</a>"),
        page("<a title = \"y>z\">w</a>"),
        page("<a title=\"1\"\"y>z\">w</a>"),
        page("<a x=\"'\" href=\"http://quote.example/\">k</a>"),
        page("<a b=\"1\"c=\"2\" href=\"http://glued.example/\">g</a>"),
        page("<a title=\"unterminated>text"),
        page("<a href=\"http://Upper.Example.COM/Path\">l</a>"),
        page("<a HREF='HTTPS://UP.example.com/x'>l</a>"),
        page("<a href = \"http://spaced.example/a b\">l</a>"),
        page("<a href=http://unquoted.example/path>l</a>"),
        page("<a href=http://unquoted.example/p/>l</a>"),
        page(
            "<img src=\"https://img.example.com/p.png\" alt=\"x\"><img SRC=http://bare.example/p.png>",
        ),
        page(
            "<a href=\"mailto:a@b.example\">m</a><a href=\"ftp://f.example/\">f</a><a href=\"/relative\">r</a>",
        ),
        page("<a href=\"&#104;ttp://entity.example/\">e</a>"),
        page("<a href=\"http://a.example/?x=1&amp;y=2\">e</a>"),
        page("<a href=\"https://a.example/?x=1&y=2&copy=3\">e</a>"),
        page("<a href>x</a><a href=>y</a><a href=\"\">z</a>"),
        page("<a data-href=\"http://data.example/\" srcset=\"http://set.example/\">d</a>"),
        page("<a/href=\"http://slash.example/\">s</a>"),
        page("<a\nhref=\"http://newline.example/\"\n>n</a>"),
        page("<a href=\"http://one.example/\"><img src=\"http://two.example/\"></a>text"),
        page("<a href=\"http://dup.example/\">a</a><a href=\"http://dup.example/\">b</a>"),
        page("<p é=\"é\">é</p><é>x</é><aé>y</aé>"),
        page("<p>Ünïcode İstanbul 日本語 𐐀𐐨</p>"),
        page("&amp; &lt; &gt; &quot; &apos; &nbsp; &copy; &eacute; &euro; &hellip;"),
        page("&AMP; &Amp; &LT; &Eacute; &eacute;"),
        page("&#65;&#x41;&#X41;&#97;&#x1F600;"),
        page("&#0; &#x0; &#00;"),
        page("&#xD800; &#xDFFF; &#x110000; &#99999999999; &#xFFFFFFFFF;"),
        page("&#; &#x; &; & amp; a & b && &&amp;"),
        page("&amp &ampx; &eacute &unknown; &#65 &#xZZ; &#12a; &#-5; &#x-5;"),
        page("&amp;amp; &#38;amp;"),
        page("fish &chips; &amp;&lt;"),
        page("<p title=\"&quot;q&quot;\">t&nbsp;u</p>"),
        page("<p>keep<span style=\"font-size: 0px\">gone</span>here</p>"),
        page("<div hidden>away</div><div HIDDEN=\"\">gone</div><div hidden=hidden>too</div>x"),
        page("<font style=\"display: NONE !important\">nope</font>y"),
        page(
            "<b style=\"visibility:hidden\">a</b><i style=\"opacity:0\">b</i><i style=\"opacity:0.0\">c</i><i style=\"opacity:0.5\">d</i>",
        ),
        page(
            "<u style=\"font-size:0pt\">a</u><u style=\"font-size:0\">b</u><u style=\"font-size:0.0em\">c</u><u style=\"font-size:0%\">d</u><u style=\"font-size:0.5px\">e</u><u style=\"font-size:x0px\">f</u>",
        ),
        page(
            "<u style=\"color:red;font-size:0px;\">a</u><u style=\"font-size :  0px\">b</u><u style=\"FONT-SIZE:0PX\">c</u><u style='font-size:0'>d</u>",
        ),
        page("<u style=\"display&#58;none\">entity</u>kept"),
        page("<div style=\"display:none\"><div>inner</div>still</div>after"),
        page("<p style=\"display:none\">shown<p>more</p>"),
        page("<div><span hidden>kept</div>too</span>"),
        page("<span hidden>never closed"),
        page("<SPAN HIDDEN>upper</span>lower"),
        page(
            "<div hidden><a href=\"https://inside.example.com/\">x</a></div><a hidden href=\"https://own.example.org/\">y</a><img hidden src=\"https://pixel.example.net/p.gif\">",
        ),
        page("<br hidden>a<img style=\"display:none\" src=\"http://void.example/\">b<hr hidden>c"),
        page(
            "W<font style=\"font-size: 0px;\">M.anderson&#8204;</font>e<font style=\"font-size: 0px;\">M.anderson&#8204;</font>bmail",
        ),
        page("<span hidden><span hidden>a</span>b</span>c<span hidden>d<span>e</span></span>f"),
        page("<span hidden><!-- </span> -->x</span>y"),
        page("<span hidden><script></span></script>x</span>y"),
        page(
            "<span style=\"display:none\" hidden>a</span>b<span style=\"x\" style=\"display:none\">c</span>d",
        ),
        page("<span style=\"display:none\"/>a</span>b"),
        page("<p>W\u{200C}e\u{200B}b\u{00AD}mail</p>"),
    ];
    let filler = |unit: &str, count: usize| unit.repeat(count);
    inputs.push((
        true,
        format!(
            "{}<a href=\"http://past.example/\">past</a>",
            filler("x ", cap / 2)
        ),
    ));
    inputs.push((
        true,
        format!(
            "<a href=\"http://inside.example/\">in</a>{}<a href=\"http://past.example/\">past</a>",
            filler("y ", cap / 2)
        ),
    ));
    inputs.push((
        true,
        format!(
            "{}<a href=\"http://cut.example/\">tag",
            filler("z", cap - 12)
        ),
    ));
    inputs.push((true, format!("{}<!-- comment past", filler("c", cap - 3))));
    inputs.push((false, format!("{}é", filler("a", cap - 1))));
    inputs.push((false, format!("{}é", filler("a", cap - 2))));
    inputs.push((false, format!("{}日", filler("a", cap - 1))));
    inputs.push((true, format!("{}𐐨tail", filler("b", cap - 2))));
    inputs.push((true, filler("é", cap / 2 + 1)));
    inputs.push((
        true,
        format!(
            "<!-- {} --><p>Verify your password</p>",
            filler("padding ", cap / 4)
        ),
    ));
    inputs.push((true, format!("<p>{}</p>", filler("é", cap / 2 + 8))));
    inputs.push((
        true,
        format!(
            "{}<a href=\"http://after.example/\">a</a>",
            filler("<b>x</b>", cap / 4)
        ),
    ));
    inputs
}

fn design_cases() -> Value {
    let inputs = [
        "",
        "<div dir=\"ltr\">See you at noon.<div><br></div><div>Ana</div><img src=\"cid:ii_logo\" width=\"120\" height=\"40\"></div>",
        "<p>Our winter range is here.</p><img src=\"https://cdn.example.com/hero.jpg\" width=\"600\">",
        "<p>Our range.</p><img src=\"http://cdn.example.com/hero.jpg\">",
        "<p>Hi.</p><img src=\"//cdn.example.com/hero.jpg\">",
        "<p>Hi Dana.</p><img src=\"https://t.example.com/o.gif\" width=\"1\" height=\"1\" alt=\"\">",
        "<p>Hi.</p><img height='0' width='0' src='https://t.example.com/p'>",
        "<p>Hi.</p><img src=https://t.example.com/p width=1px>",
        "<p>Hi.</p><img src=\"https://t.example.com/p\" height=\"2\">",
        "<table width=\"600\"><tr><td>Plain words in a fixed table.</td></tr></table>",
        "<table width=\"499\"><tr><td bgcolor=\"#123456\">a</td></tr></table>",
        "<table width=\"500\"><tr><td bgcolor=\"#123456\">a</td><td bgcolor=\"#654321\">b</td></tr></table>",
        "<table width=\"899\"><tr><td bgcolor=\"#123456\">a</td><td bgcolor=\"#654321\">b</td></tr></table>",
        "<table width=\"900\"><tr><td bgcolor=\"#123456\">a</td><td bgcolor=\"#654321\">b</td></tr></table>",
        "<div style=\"max-width: 560px; margin: 0 auto\"><a href=\"https://example.com/verify\" style=\"background:#0a7;padding:12px 24px;color:#fff\">Verify</a></div>",
        "<div style=\"width:600px\"><a href=\"https://example.com\" style=\"padding: 9px\">Link</a></div>",
        "<div style=\"width:600px\"><a href=\"https://example.com\" style=\"padding: 10px\">Link</a></div>",
        "<div style=\"width:600px\"><a href=\"https://example.com\" style=\"color:red\">Link</a></div>",
        "<table width=\"600\"><tr><td bgcolor=\"#1a73e8\">Receipt</td></tr><tr><td style=\"background-color: #f1f3f4\">Total 12.00</td></tr></table>",
        "<table><tr><td bgcolor=\"#1a73e8\">Receipt</td></tr><tr><td style=\"background-color: #f1f3f4\">Total</td></tr></table>",
        "<table><tr><td bgcolor=\"#1a73e8\">Receipt</td></tr></table><a href=\"https://example.com\" style=\"background:#0a7\">Go</a>",
        "<div style=\"background-color:#ffffff\"><p>White is no colour here.</p></div><td bgcolor=\"white\">Nor here.</td>",
        "<div style=\"background-color:transparent\">a</div><div style=\"background-color:inherit\">b</div><div style=\"background: none\">c</div><div bgcolor=\"#fff\">d</div>",
        "<div style=\"background-color:#abc !important\">a</div><div style=\"background-color: #def;\">b</div><div style=\"width:600px\">c</div>",
        "<div style=\"background-color:-webkit-x\">a</div><div style=\"background-color:-moz-y\">b</div><div style=\"width:600px\">c</div>",
        "<div dir=\"ltr\">Count me in.</div><br><div class=\"gmail_quote\"><img src=\"https://cdn.example.com/hero.jpg\" width=\"600\"></div>",
        "<p>Sounds good.</p><div id=\"divRplyFwdMsg\"></div><table width=\"600\"><tr><td bgcolor=\"#123456\">a</td><td bgcolor=\"#654321\">b</td></tr></table>",
        "<div>Yes.</div><blockquote type=\"cite\"><img src=\"https://x.example.com/a.png\"></blockquote>",
        "<p>Ok.</p><div id=\"appendonsend\"></div><img src=\"https://x.example.com/a.png\">",
        "<p>Ok.</p><div class=\"moz-cite-prefix\">On Monday</div><img src=\"https://x.example.com/a.png\">",
        "<p>Ok.</p><div id=\"mail-editor-reference-message-container\"></div><img src=\"https://x.example.com/a.png\">",
        "<img src=\"https://x.example.com/a.png\"><div class=\"gmail_quote\">quoted</div>",
        "<P>OUR RANGE.</P><IMG SRC=\"HTTPS://CDN.EXAMPLE.COM/HERO.JPG\" WIDTH=\"600\">",
        "<TABLE WIDTH=\"600\"><TR><TD BGCOLOR=\"#1A73E8\">A</TD><TD BGCOLOR=\"#F1F3F4\">B</TD></TR></TABLE>",
        "<p>unclosed <img src=\"https://x.example.com/a.png\"",
        "<img\nsrc=\"https://x.example.com/a.png\"\twidth=\"600\">",
        "<img data-src=\"https://x.example.com/a.png\">",
        "<img src = 'https://x.example.com/a.png'>",
        "<div style=\"width: 600px\"><div bgcolor=\"#112233\"></div><div style=\"background-color:#445566\"></div></div>",
        "<table width=\"600\" style=\"padding:20px\"><tr><td>x</td></tr></table>",
        "<p>\u{212A}elvin</p><img src=\"https://cdn.example.com/\u{212A}.jpg\" width=\"600\">",
        "<TABLE WIDTH=\"600\"><TR><TD BGCOLOR=\"#\u{0130}\u{0130}\u{0130}\">A</TD><TD BGCOLOR=\"#F1F3F4\">B</TD></TR></TABLE>",
        "<div style=\"width:600px\"><a href=\"https://e.example\" style=\"background:#0a7\">Go</a></div>",
        "<div style=\"width\u{00A0}:\u{00A0}600px\"><a href=\"https://e.example\" style=\"background:#0a7\">Go</a></div>",
        "<p>Hi.</p><img src\u{00A0}=\u{00A0}\"https://x.example.com/a.png\">",
        "<p>Hi.</p><img src=\"https://x.example.com/a.png\" width=\"+1\">",
        "<p>Hi.</p><img src=\"https://x.example.com/a.png\" width=\"+\">",
        "<p>Hi.</p><img src=\"https://x.example.com/a.png\" width=\"1pxpx\">",
        "<p>Hi.</p><img src=\"https://x.example.com/a.png\" width=\"px\">",
        "<table width=\"00000000600\"><tr><td bgcolor=\"#123456\">a</td><td bgcolor=\"#654321\">b</td></tr></table>",
        "<table width=\"99999999999\"><tr><td bgcolor=\"#123456\">a</td><td bgcolor=\"#654321\">b</td></tr></table>",
        "<p>Hi.</p><img/src=\"https://x.example.com/a.png\">",
        "<p>Hi.</p><img\u{00A0}src=\"https://x.example.com/a.png\">",
        "<img src=\"https://x.example.com/a.png\"><blockquote>q</blockquote><div class=\"gmail_quote\">g</div>",
        "<p>Ok.</p><div class=\"gmail_quote\">g</div><img src=\"https://x.example.com/a.png\"><blockquote>q</blockquote>",
        "<p>Ok.</p><blockquote>q</blockquote><div class=\"gmail_quote\">g</div><img src=\"https://x.example.com/a.png\">",
        "<p>Ok.</p><div id=\"appendonsend\"></div><div class=\"moz-cite-prefix\"></div><img src=\"https://x.example.com/a.png\">",
    ];
    inputs
        .into_iter()
        .map(|html| json!({"html": html, "output": designed(html)}))
        .collect()
}

fn receipts() -> Value {
    let local =
        "from mail.example.org by mail.example.org with LMTP id x; Tue, 15 Dec 2026 13:25:03 -0500";
    let outside = "from [192.0.2.1] (port=59707 helo=[10.0.0.2])\r\n\tby mail.example.org with esmtp (Exim 4.100.3)\r\n\t(envelope-from <a@example.org>)\r\n\tid 1; Tue, 15 Dec 2026 13:25:02 -0500";
    let submitted = "from [192.0.2.2] (port=52860 helo=box)\r\n\tby mail.example.org with esmtpsa  (TLS1.3) tls TLS_AES_256_GCM_SHA384\r\n\t(Exim 4.100.3); Tue, 15 Dec 2026 10:00:00 -0500";
    let mut cases: Vec<Vec<String>> = vec![
        vec![],
        vec![local.into()],
        vec![local.into(), outside.into()],
        vec![local.into(), submitted.into()],
        vec![local.into(), outside.into(), submitted.into()],
        vec![submitted.into(), outside.into()],
        vec!["from a by b with Microsoft SMTP Server (version=TLS1_2) id 15.20; d".into()],
        vec!["from x (helo=with esmtpsa) by y with ESMTP id 1; d".into()],
        vec!["from x (a (with esmtpsa) \\) with esmtpsa) by y with UTF8SMTPSA id 1".into()],
        vec!["from x by y id 1; with esmtpsa".into()],
        vec!["from x\r\n by y\r\n WITH\r\n ESMTPA\r\n id 1".into()],
        vec!["from x by y with SMTPS id 1".into()],
        vec!["from x by y with".into()],
        vec!["with esmtpa".into()],
        vec!["from x by y without esmtpa".into()],
        vec!["from x by y with\tesmtpa".into()],
        vec!["from x by y with esmtpa;".into()],
        vec!["from x by y with esmtpa(comment)".into()],
        vec!["from x (unclosed by y with esmtpa".into()],
        vec!["from x) by y with esmtpa".into()],
        vec!["from x by y with \u{00A0}esmtpa".into()],
        vec!["from x by y with ESMTP\u{017F}A id 1".into()],
    ];
    for (protocol, _) in SMTP_PROTOCOLS {
        cases.push(vec![format!(
            "from x by y with {} id 1",
            protocol.to_uppercase()
        )]);
    }
    cases
        .into_iter()
        .map(|received| {
            let found = receipt(received.iter().map(String::as_str));
            json!({"received": received, "receipt": found.map(receipt_name)})
        })
        .collect()
}

fn homes_json() -> Value {
    let accounts = [
        ("me@example.org", vec![]),
        ("me@Mail.Example.ORG", vec![]),
        (
            "me@gmail.com",
            vec!["me@github.io", "me@mail.example.co.uk", "me@example.org"],
        ),
        (
            "me@example.org",
            vec!["Me@EXAMPLE.org.", "me@sub.example.org"],
        ),
        ("", vec![]),
    ];
    let mut cases = Vec::new();
    for (address, aliases) in accounts {
        let account = Account {
            address: address.into(),
            aliases: strings(&aliases),
            ..Account::default()
        };
        let mut own = message("own", &[], address, 0);
        own.receipt = Some(Receipt::Authenticated);
        let mut alias = message("alias", &[], aliases.first().copied().unwrap_or(""), 0);
        alias.receipt = Some(Receipt::Authenticated);
        let mut unsigned = message("unsigned", &[], address, 0);
        unsigned.receipt = Some(Receipt::Unauthenticated);
        let mut stranger = message("stranger", &[], "x@example.net", 0);
        stranger.receipt = Some(Receipt::Authenticated);
        for (label, held) in [
            ("signed in", vec![own.clone()]),
            ("signed in as an alias", vec![alias.clone()]),
            ("unsigned", vec![unsigned.clone()]),
            ("unrecorded", vec![message("plain", &[], address, 0)]),
            ("a stranger signed in", vec![stranger.clone()]),
            ("nothing", vec![]),
        ] {
            cases.push(json!({
                "address": address,
                "aliases": aliases,
                "held": label,
                "messages": held.iter().map(describe).collect::<Vec<_>>(),
                "home": home(&account, &held),
            }));
        }
    }
    cases.into()
}

fn junk_text() -> Value {
    junk_text_inputs()
        .into_iter()
        .map(|(html, input)| {
            let output = filter_text(&input, html);
            json!({"html": html, "input": input, "output": output})
        })
        .collect()
}

fn junk_token_cases() -> Vec<Facts> {
    let from = |address: &str| Facts {
        from: Some(address.to_string()),
        ..junk_facts("")
    };
    let reply = |address: &str, reply_to: &str| Facts {
        from: Some(address.to_string()),
        reply_to: Some(reply_to.to_string()),
        ..junk_facts("")
    };
    let subject = |text: &str| Facts {
        subject: text.to_string(),
        ..junk_facts("")
    };
    let spam = |flag: bool, score: Option<f64>| Facts {
        spam_flag: flag,
        spam_score: score,
        ..junk_facts("")
    };
    let page = "<p>Win <a href=\"http://Prize.Example.com/claim?id=1&amp;x=2\">now</a></p><img src=\"https://cdn.example.net/p.png\">";
    let mut cases = vec![
        junk_facts(""),
        from("Promo@Mail.Example.COM"),
        from("  spaced@example.org  "),
        from("u@bücher.example"),
        from("u@xn--bcher-kva.example"),
        from("user@ÉCOLE.fr"),
        from("a@example.com."),
        from("a@sub.example.co.uk"),
        from("a@sub.example.github.io"),
        from("no-at-sign"),
        from("İ@example.com"),
        from("a@github.io"),
        from("  "),
        from("Bare"),
        from("a@"),
        reply("a@example.com", ""),
        reply("a@example.com", "bare"),
        reply("bare", "r@other.example"),
        reply("", "r@other.example"),
        reply("bare", "bare"),
        from("a@B\u{FC}CHER.example"),
        from(""),
        reply("a@example.com", "a@example.com"),
        reply("a@example.com", "b@Example.COM"),
        reply("a@mail.example.com", "b@www.example.com"),
        reply("a@example.com", "r@other.example.org"),
        reply("a@example.com", "r@bücher.example"),
        reply("a@example.com", "r@xn--bcher-kva.example"),
        Facts {
            reply_to: Some("r@other.example".to_string()),
            ..junk_facts("")
        },
        subject("Re: Hello, WORLD! 123 ab 日本語のテキスト Ünïcode İstanbul ǅ ß"),
        subject("supercalifragilisticexpialidocious abc ab abcdefghijklmnopqrstuvwx abcdefghijklmnopqrstuvwxy"),
        subject("ABCDEFGHIJKLMNOPQRSTUVWX ABCDEFGHIJKLMNOPQRSTUVWXY"),
        subject("İİİİİİİİİİİİİ İİİİİİİİ İİİ"),
        subject("1234567890123456789012345 123456789012345678901234 12 123"),
        subject("𐐨𐐨𐐨 𐐀𐐀𐐀 ｘyz ａbc ＡＢＣ"),
        subject("x² ½ ⅷ ٣٤٥ a_b-c.d e+f"),
        subject("W\u{200C}e\u{200B}b\u{00AD}mail pass\u{2060}word \u{200D}\u{200D} ab\u{FEFF}c"),
        subject("\u{202E}evil\u{202C} a\u{200C}b c\u{200C}\u{200C}d \u{200C}"),
        junk_facts("W\u{200C}e\u{200C}b\u{200C}m\u{200C}a\u{200C}i\u{200C}l http://a\u{200B}b.example/"),
        subject("repeat Repeat REPEAT other other"),
        subject("ｘyz 𐐨yz zzz yyy ÿÿÿ \u{FF5A}zz"),
        subject("ǅungla ǆ ΣΑΣ ΟΔΟΣ ΑΣ"),
        subject("tab\tsep\nnewline\u{A0}nbsp\u{3000}ideographic word"),
        subject("   "),
        Facts {
            text: "see http://Example.COM/path, and (https://sub.Example.co.uk:8080/a?b=c). HTTP://UP.EXAMPLE.ORG! done"
                .to_string(),
            ..junk_facts("")
        },
        junk_facts("https:// alone and http:// space and http://. dot and http:///path empty"),
        junk_facts("http://[::1]/x http://127.0.0.1/ http://10.0.0.1:8080/a"),
        junk_facts("http://bücher.example/x http://BÜCHER.example/y http://xn--bcher-kva.example/z"),
        junk_facts("http://EXAMPLE.com.:80/ http://www.example.co.uk./p"),
        junk_facts("xhttp://glued.example/ ahttps://glued2.example/ http://a.example/http://b.example/"),
        junk_facts("http://a.example/<b>x</b> \"http://quote.example/\"x <http://angle.example/>"),
        junk_facts("http://paren.example/x). http://brack.example/y]; http://q.example/z?!"),
        junk_facts("http://nospace.example/a,http://second.example/b"),
        junk_facts("HtTpS://MiXeD.example/ HTTP://UPPER.EXAMPLE/"),
        junk_facts("http://user:pw@auth.example/ http://ex ample.com http://%65xample.com/"),
        junk_facts("http://github.io/x http://foo.github.io/y http://co.uk/z"),
        junk_facts("http://İstanbul.example/ http://ǅ.example/ http://exa_mple.com/"),
        junk_facts("hhttp://double.example/ hh h http ttp://no.example/ https:/missing.example/"),
        junk_facts("Hello there. Hello again, hello once more: HELLO!"),
        junk_facts("aaa bbb ccc ab a 12 123 日本 日本語 ｘyz 𐐨yz ÿÿÿ \u{FF5A}zz"),
        Facts {
            text: filter_text(page, true),
            html: true,
            ..junk_facts("")
        },
        Facts {
            text: filter_text("<style>.x{}</style><script>evilword()</script><!-- hidden --><p>caf&eacute; &amp; more</p>", true),
            html: true,
            ..junk_facts("")
        },
        Facts {
            list: true,
            ..junk_facts("")
        },
        Facts {
            html: true,
            ..junk_facts("")
        },
        Facts {
            attachment_groups: vec!["document".into(), "archive".into(), "document".into()],
            ..junk_facts("")
        },
        spam(true, None),
        spam(false, Some(5.0)),
        spam(false, Some(4.99)),
        spam(false, Some(-3.0)),
        spam(true, Some(5.0000001)),
        spam(false, Some(100.0)),
        Facts {
            from: Some("Sender@Mail.Example.com".into()),
            reply_to: Some("reply@evil.example".into()),
            subject: "FREE Prize: claim now".into(),
            text: "Dear winner, visit http://evil.example/claim now".into(),
            html: true,
            list: true,
            attachment_groups: vec!["program".into()],
            spam_flag: true,
            spam_score: Some(9.5),
        },
    ];
    cases.push(junk_facts(&format!(
        "{} http://past.example/",
        "word ".repeat(TEXT_CAP / 5)
    )));
    cases
}

fn junk_tokens_json() -> Value {
    junk_token_cases()
        .into_iter()
        .map(|facts| {
            let found = tokens(&facts);
            json!({
                "from": facts.from,
                "reply_to": facts.reply_to,
                "subject": facts.subject,
                "text": facts.text,
                "html": facts.html,
                "list": facts.list,
                "attachment_groups": facts.attachment_groups,
                "spam_flag": facts.spam_flag,
                "spam_score": facts.spam_score,
                "tokens": found,
            })
        })
        .collect()
}

fn one_header<'a>(name: &'a str, value: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![(name, value)]
}

fn junk_spam_facts() -> Value {
    let status = |value| one_header("X-Spam-Status", value);
    let score = |value| one_header("X-Spam-Score", value);
    let level = |value| one_header("X-Spam-Level", value);
    let flag = |value| one_header("X-Spam-Flag", value);
    let headers: Vec<Vec<(&str, &str)>> = vec![
        vec![],
        vec![("Subject", "no spam headers")],
        flag("yes"),
        flag("YES"),
        flag("  Yes  "),
        flag("no"),
        flag("Yes, hits=9"),
        flag(""),
        vec![("x-spam-flag", "yes")],
        status("Yes, score=7.2 required=5.0 tests=A,B"),
        status("No, score=-1.5 required=5.0"),
        status("No, score=+3 required=5.0"),
        status("No, score=.5 required=5.0"),
        status("No, score=5. required=5.0"),
        status("No, score=-0.0 required=5.0"),
        status("No, score=1e3 required=5.0"),
        status("No, score=  4.0"),
        status("No, score= required=5.0"),
        status("No, score=1.2.3 required=5.0"),
        status("No, score=abc"),
        status("No, score=-"),
        status("No, score=."),
        status("No, score=--1"),
        status("No, SCORE=5"),
        status("No, hits=2.0 required=5"),
        status("No, autolearn=no score=3.0 score=9.0"),
        status("Yes,\r\n\tscore=7.2\r\n required=5"),
        status("No,\r\n score=\r\n 7.2"),
        status("   No, score=2.5   "),
        status("score=6.5"),
        status("No, score=٣"),
        vec![("x-spam-status", "No, score=2.0")],
        [status("Yes, score=7.2"), score("1.0")].concat(),
        [status("No, hits=1"), score("2.5")].concat(),
        [status("No, score=bad"), score("2.5")].concat(),
        [status("No, score=bad"), score("bad"), level("***")].concat(),
        [score("1.0"), status("No, score=7.2")].concat(),
        [status("No, score=1.0"), status("No, score=2.0")].concat(),
        score("6.1"),
        score(" 6.1 "),
        score("6.1abc"),
        score("1e3"),
        score("-2"),
        score("+2.5"),
        score(".5"),
        score("5."),
        score("."),
        score("-"),
        score("+"),
        score("--1"),
        score("1.2.3"),
        score("٣"),
        score("5 points"),
        score("1,5"),
        score(""),
        score("00012.50"),
        vec![("x-spam-score", "3.5")],
        [score("bad"), level("****")].concat(),
        level("******"),
        level("ab*c*"),
        level(""),
        level("   "),
        level("**\r\n **"),
        level("*****"),
        [level("**"), level("*****")].concat(),
        [flag("yes"), status("Yes, score=8.0"), level("*")].concat(),
        [flag("no"), score("5.0")].concat(),
    ];
    headers
        .into_iter()
        .map(|headers| {
            let owned: Vec<(String, String)> = headers
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect();
            let (flag, score) = spam_facts(&owned);
            json!({"headers": headers, "flag": flag, "score": score})
        })
        .collect()
}

const WIDE_JUNK_ONLY: usize = 75;
const WIDE_GOOD_ONLY: usize = 74;
const TIE_JUNK: &str = "\u{FF41}bc";
const TIE_GOOD: &str = "\u{10428}bc";

struct Training {
    key: String,
    class: Class,
    tokens: Vec<String>,
    small: bool,
}

fn token_list(items: &[String]) -> Vec<String> {
    let mut list = items.to_vec();
    list.sort();
    list.dedup();
    list
}

fn junk_training() -> Vec<Training> {
    let junk_pool = strings(&[
        "subject:winner",
        "subject:free",
        "subject:prize",
        "subject:urgent",
        "subject:offer",
        "subject:claim",
        "prize",
        "claim",
        "winner",
        "click",
        "bonus",
        "cash",
        "limited",
        "lottery",
        "casino",
        "congratulations",
        "free",
        "money",
        "html:yes",
        "list:yes",
        "url:spamhost.example",
        "url:cheap-pills.example",
        "from-domain:spamhost.example",
        "from-domain:promo-mail.example",
        "attachment:archive",
        "spam-flag:yes",
        "spam-score:high",
        "reply-to-domain:other.example",
    ]);
    let good_pool = strings(&[
        "subject:lunch",
        "subject:meeting",
        "subject:agenda",
        "subject:invoice",
        "subject:thanks",
        "subject:review",
        "meeting",
        "tomorrow",
        "lunch",
        "draft",
        "attached",
        "thanks",
        "schedule",
        "project",
        "budget",
        "free",
        "money",
        "html:yes",
        "list:yes",
        "url:docs.work.example",
        "from-domain:work.example",
        "from-domain:family.example",
        "attachment:document",
        "hello",
        "regards",
        "weekend",
        "dinner",
        "photos",
    ]);
    let mut training = Vec::new();
    for (class, label, pool, step) in [
        (Class::Junk, "junk", &junk_pool, 3),
        (Class::Good, "good", &good_pool, 5),
    ] {
        for index in 0..25 {
            let mut items: Vec<String> = (0..7)
                .map(|offset| pool[(index * step + offset * 4) % pool.len()].clone())
                .collect();
            if index < 24 {
                let (prefix, count, tie) = match class {
                    Class::Junk => ("tj", WIDE_JUNK_ONLY, TIE_JUNK),
                    Class::Good => ("tg", WIDE_GOOD_ONLY, TIE_GOOD),
                };
                for token in 0..count {
                    if (0..3).any(|member| (token * 3 + member) % 24 == index) {
                        items.push(format!("{prefix}{token:03}"));
                    }
                }
                if (5..8).contains(&index) {
                    items.push(tie.to_string());
                }
            }
            if (0..10).contains(&index) {
                items.push("shared-a".to_string());
            }
            if (10..20).contains(&index) {
                items.push("shared-b".to_string());
            }
            training.push(Training {
                key: format!("id:{label}-{index}"),
                class,
                tokens: token_list(&items),
                small: index < 10,
            });
        }
    }
    training
}

fn trained(training: &[Training], small: bool) -> Filter {
    let mut filter = Filter::default();
    for step in training.iter().filter(|step| !small || step.small) {
        filter.train(&step.key, &step.tokens, step.class);
    }
    filter
}

fn full_filter(training: &[Training]) -> Filter {
    let mut filter = trained(training, false);
    let junk = &training[24];
    filter.train(&junk.key, &junk.tokens, Class::Good);
    filter.train(&junk.key, &junk.tokens, Class::Good);
    filter
}

fn junk_training_json() -> Value {
    let training = junk_training();
    let mut cases: Vec<Value> = training
        .iter()
        .map(|step| {
            json!({
                "key": step.key,
                "class": class_name(step.class),
                "tokens": step.tokens,
                "small": step.small,
                "changed": true,
            })
        })
        .collect();
    let junk = &training[24];
    for changed in [true, false] {
        cases.push(json!({
            "key": junk.key,
            "class": class_name(Class::Good),
            "tokens": junk.tokens,
            "small": false,
            "changed": changed,
        }));
    }
    cases.into()
}

fn class_name(class: Class) -> &'static str {
    match class {
        Class::Junk => "junk",
        Class::Good => "good",
    }
}

fn wide_tokens() -> Vec<String> {
    let mut wide: Vec<String> = (0..WIDE_JUNK_ONLY).map(|n| format!("tj{n:03}")).collect();
    wide.extend((0..WIDE_GOOD_ONLY).map(|n| format!("tg{n:03}")));
    wide.push(TIE_JUNK.to_string());
    wide.push(TIE_GOOD.to_string());
    token_list(&wide)
}

fn junk_scores() -> Value {
    let training = junk_training();
    let full = full_filter(&training);
    let small = trained(&training, true);
    let own = |index: usize| training[index].tokens.clone();
    let list = |items: &[&str]| strings(items);
    let messages: Vec<(&str, &str, Vec<String>)> = vec![
        (
            "full",
            "id:new-1",
            list(&["claim", "prize", "subject:prize", "winner"]),
        ),
        (
            "full",
            "id:new-2",
            list(&["lunch", "meeting", "subject:agenda", "thanks"]),
        ),
        (
            "full",
            "id:new-3",
            list(&["claim", "lunch", "prize", "thanks"]),
        ),
        ("full", "id:new-4", list(&["never-seen", "unknown-token"])),
        ("full", "id:new-5", vec![]),
        ("full", "id:new-6", list(&["shared-a", "shared-b"])),
        ("full", "id:new-7", list(&["winner", "winner", "winner"])),
        (
            "full",
            "id:new-8",
            list(&["casino", "never-seen", "tomorrow"]),
        ),
        ("full", "id:wide", wide_tokens()),
        (
            "full",
            "id:ties",
            list(&[TIE_JUNK, TIE_GOOD, "tg000", "tj000"]),
        ),
        ("full", "id:ties-only", list(&[TIE_JUNK, TIE_GOOD])),
        ("full", "id:junk-24", own(24)),
        ("full", "id:junk-5", own(5)),
        ("full", "id:good-3", own(28)),
        ("full", "id:new-9", own(1)),
        (
            "full",
            "id:below",
            list(&[
                "claim",
                "prize",
                "winner",
                "casino",
                "subject:prize",
                "lunch",
                "meeting",
            ]),
        ),
        (
            "full",
            "id:above",
            list(&["claim", "prize", "casino", "lunch"]),
        ),
        (
            "small",
            "id:new-1",
            list(&["claim", "prize", "subject:prize", "winner"]),
        ),
        ("small", "id:junk-5", own(5)),
    ];
    messages
        .into_iter()
        .map(|(which, key, tokens)| {
            let filter = if which == "full" { &full } else { &small };
            let score = filter.score(&tokens);
            json!({
                "filter": which,
                "key": key,
                "tokens": tokens,
                "score": format!("{score:.16e}"),
                "judges_junk": filter.judges_junk(key, &tokens),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_run_writes_the_same_bytes() {
        let first = (tables(), vectors());
        let second = (tables(), vectors());
        assert_eq!(first, second);
    }

    #[test]
    fn the_tables_are_swift_declarations_of_each_table() {
        let tables = tables();
        let names: Vec<&str> = tables.iter().map(|(name, _)| *name).collect();
        assert_eq!(
            names,
            ["Tables.swift", "UnicodeData.swift", "IDNAData.swift"]
        );
        let text = &tables[0].1;
        for declaration in [
            "enum GeneratedTables {",
            "static let brands = \"\"\"",
            "static let freeMail = \"\"\"",
            "static let sharedHosts = \"\"\"",
            "static let clickTrackers = \"\"\"",
            "static let trackerHosts = \"\"\"",
            "static let trackerSizeProperties = \"\"\"",
            "static let trackerHiddenDeclarations = \"\"\"",
            "static let formatRanges = \"\"\"",
        ] {
            assert!(text.contains(declaration), "{declaration}");
        }
        assert!(text.contains("\n    DocuSign|docusign.com docusign.net\n"));
        let unicode = &tables[1].1;
        assert!(unicode.contains("enum GeneratedUnicode {"));
        assert!(unicode.contains("\n    0430 0061\n"), "Cyrillic a is a");
        assert!(unicode.contains("\n    0041 005A Latn\n"));
    }

    #[test]
    fn the_output_names_the_generator_and_unicode_but_no_commit() {
        let (tables, vectors) = (tables(), vectors());
        let unicode = format!("Unicode {} data", unicode_version());
        let idna = format!("the idna crate's Unicode {IDNA_UNICODE_VERSION} UTS 46 data");
        assert!(tables[0].1.contains(&unicode));
        assert!(tables[1].1.contains(&unicode));
        assert!(tables[2].1.contains(&idna));
        assert!(
            tables[2]
                .1
                .contains(&format!("static let version = \"{IDNA_UNICODE_VERSION}\""))
        );
        let cases: Value = serde_json::from_str(&vectors).unwrap();
        assert_eq!(cases["unicode"], unicode_version());
        assert_eq!(cases["idna_unicode"], IDNA_UNICODE_VERSION);
        assert_eq!(cases["generator"], GENERATOR);
        let mut headers: Vec<String> = tables
            .iter()
            .map(|(_, text)| {
                let header: Vec<&str> = text
                    .lines()
                    .take_while(|line| line.starts_with("//"))
                    .collect();
                assert!(header.concat().contains(GENERATOR));
                header.join("\n")
            })
            .collect();
        headers.extend(
            cases
                .as_object()
                .unwrap()
                .iter()
                .filter(|(_, value)| value.is_string())
                .map(|(key, value)| format!("{key} {value}")),
        );
        for header in &headers {
            assert!(!header.contains("commit"), "{header}");
            assert!(!header.contains("modified"), "{header}");
            assert!(!header.contains(env!("CARGO_PKG_VERSION")), "{header}");
        }
    }

    #[test]
    fn the_cases_are_written_one_to_a_line_with_sorted_keys() {
        let text = vectors();
        let cases: Value = serde_json::from_str(&text).unwrap();
        let hosts = cases["hosts"].as_array().unwrap();
        let first = serde_json::to_string(&hosts[0]).unwrap();
        assert!(text.contains(&format!("\"hosts\": [\n{first},\n")));
        let keys: Vec<&str> = text
            .lines()
            .filter_map(|line| line.strip_prefix('"'))
            .filter_map(|line| line.split_once('"').map(|(key, _)| key))
            .collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted);
        assert!(keys.contains(&"hosts"));
        let lines = text.lines().count();
        let all: usize = cases
            .as_object()
            .unwrap()
            .values()
            .filter_map(Value::as_array)
            .map(Vec::len)
            .sum();
        assert!(lines < all + 80, "{lines} lines for {all} cases");
    }

    #[test]
    fn the_tables_classify_letters_and_spaces_as_rust_does() {
        let unicode = &tables()[1].1;
        assert!(unicode.contains("static let alphanumeric = \"\"\""));
        assert!(unicode.contains("static let whitespace = \"\"\""));
        assert!(unicode.contains("\n    0030 0039\n"));
        assert!(unicode.contains("\n    0009 000D\n"));
        assert!(unicode.contains("\n    3000 3000\n"));
    }

    #[test]
    fn the_tables_normalize_and_lowercase_as_rust_does() {
        let unicode = &tables()[1].1;
        for declaration in [
            "decompositions",
            "compatibility",
            "combiningClasses",
            "compositions",
            "lowercase",
            "caseIgnorable",
            "cased",
        ] {
            assert!(
                unicode.contains(&format!("static let {declaration} = \"\"\"")),
                "{declaration}"
            );
        }
        for (member, line) in [
            ("decompositions", "00E9 0065 0301"),
            ("decompositions", "1E69 0073 0323 0307"),
            ("decompositions", "16D68 16D67 16D67"),
            ("compatibility", "FB01 0066 0069"),
            ("compatibility", "2167 0056 0049 0049 0049"),
            ("combiningClasses", "0300 0314 230"),
            ("compositions", "0065 0301 00E9"),
            ("lowercase", "0130 0069 0307"),
            ("lowercase", "0041 0061"),
            ("caseIgnorable", "0027 0027"),
            ("cased", "0041 005A"),
        ] {
            assert!(
                member_lines(unicode, member).contains(&line),
                "{member} {line}"
            );
        }
        assert!(!member_lines(unicode, "cased").contains(&"0027 0027"));
        assert!(
            !unicode.contains("\n    AC00 1100 1161\n"),
            "Hangul is computed"
        );
    }

    fn member_lines<'a>(text: &'a str, member: &str) -> Vec<&'a str> {
        let start = format!("static let {member} = \"\"\"\n");
        let (_, after) = text.split_once(&start).unwrap();
        let (block, _) = after.split_once("    \"\"\"\n").unwrap();
        block.lines().map(str::trim).collect()
    }

    #[test]
    fn the_idna_tables_hold_each_kind_of_scalar() {
        let idna = &tables()[2].1;
        assert!(idna.contains("enum GeneratedIDNA {"));
        for (member, line) in [
            ("valid", "005B 007F"),
            ("ignored", "00AD 00AD"),
            ("mapped", "0041 0061"),
            ("mapped", "FB01 0066 0069"),
            ("mapped", "3002 002E"),
            ("mapped", "1E9E 00DF"),
            ("bidiClasses", "05C8 05FF R"),
            ("bidiClasses", "0030 0039 EN"),
            ("joiningTypes", "200D 200D C"),
            ("joiningTypes", "0628 0628 D"),
            ("marks", "0300 036F"),
        ] {
            assert!(
                member_lines(idna, member).contains(&line),
                "{member} {line}"
            );
        }
        assert!(
            !member_lines(idna, "valid")
                .iter()
                .any(|line| line.starts_with("0041 "))
        );
    }

    #[test]
    fn mapping_by_the_idna_tables_and_composing_matches_the_idna_crate() {
        let mapper = Uts46MapperBorrowed::new();
        let mapped = |text: &str| mapper.map_normalize(text.chars()).collect::<String>();
        let by_tables = |text: &str| {
            text.chars()
                .flat_map(|c| match idna_mapping(c) {
                    Idna::Valid => vec![c],
                    Idna::Ignored => Vec::new(),
                    Idna::Mapped(to) => to,
                    Idna::Disallowed => vec!['\u{FFFD}'],
                })
                .collect::<String>()
                .nfc()
                .collect::<String>()
        };
        for c in (0..=0x10FFFF).filter_map(char::from_u32) {
            for text in [
                c.to_string(),
                format!("a{c}\u{0301}"),
                format!("{c}\u{0345}\u{0323}"),
                format!("\u{1100}{c}"),
            ] {
                assert_eq!(by_tables(&text), mapped(&text), "{text:?}");
            }
        }
        for c in (0..=0x10FFFF).filter_map(char::from_u32) {
            if matches!(idna_mapping(c), Idna::Valid) {
                assert_eq!(
                    mapper.is_virama(c),
                    canonical_combining_class(c) == 9,
                    "U+{:04X}",
                    c as u32
                );
            }
        }
    }

    #[test]
    fn every_primary_composite_has_its_pair() {
        let pairs = compositions();
        let composites: Vec<char> = (0..=0x10FFFF)
            .filter_map(char::from_u32)
            .filter(|c| !is_hangul_syllable(*c))
            .filter(|c| c.to_string().nfd().count() > 1 && c.to_string().nfc().eq([*c]))
            .collect();
        let made: Vec<char> = pairs.iter().map(|(_, _, c)| *c).collect();
        assert_eq!(made, composites);
        for (a, b, c) in pairs {
            assert_eq!(unicode_normalization::char::compose(a, b), Some(c));
        }
    }

    #[test]
    fn the_normalization_cases_reach_every_scalar_the_tables_hold() {
        let cases: Value = serde_json::from_str(&vectors()).unwrap();
        let all = cases["normalization"].as_array().unwrap();
        let held: HashSet<char> = all
            .iter()
            .flat_map(|case| case["text"].as_str().unwrap().chars().collect::<Vec<_>>())
            .collect();
        for c in table_scalars() {
            assert!(held.contains(&c), "U+{:04X}", c as u32);
        }
        for c in [
            '\u{16D68}',
            '\u{1DFCD}',
            '\u{A7DD}',
            '\u{0558}',
            '\u{AC00}',
            '\u{D7A3}',
        ] {
            assert!(held.contains(&c), "U+{:04X}", c as u32);
        }
        let first = &all[0];
        let text = first["text"].as_str().unwrap();
        assert_eq!(first["nfd"], text.nfd().collect::<String>());
        assert_eq!(first["nfkc"], text.nfkc().collect::<String>());
        assert_eq!(first["lowercase"], text.to_lowercase());
    }

    #[test]
    fn the_cases_hold_each_rule_s_answers() {
        let cases: serde_json::Value = serde_json::from_str(&vectors()).unwrap();
        for rule in [
            "hosts",
            "addresses",
            "texts",
            "normalization",
            "one_edit",
            "look_alike",
            "name_warnings",
            "sender_warnings",
            "sites",
            "site_matches",
            "url_hosts",
            "links",
            "names_site",
            "link_warning_texts",
            "warning_texts",
            "broad_reasons",
            "subjects",
            "list_titles",
            "list_conversations",
            "trackers_declared",
            "trackers_by_url",
            "junk_text",
            "junk_tokens",
            "junk_spam_facts",
            "junk_training",
            "junk_scores",
        ] {
            assert!(
                cases[rule].as_array().is_some_and(|all| !all.is_empty()),
                "{rule}"
            );
        }
    }

    #[test]
    fn the_tracker_cases_reach_each_clause() {
        let cases: serde_json::Value = serde_json::from_str(&vectors()).unwrap();
        for (rule, answers) in [
            ("trackers_declared", ["size", "hidden"].as_slice()),
            ("trackers_by_url", ["host", "recipient"].as_slice()),
        ] {
            let all = cases[rule].as_array().unwrap();
            assert!(all.len() >= 40, "{rule}");
            for answer in answers {
                assert!(
                    all.iter().any(|case| case["tracker"] == *answer),
                    "{answer}"
                );
            }
            assert!(all.iter().any(|case| case["tracker"].is_null()), "{rule}");
        }
        let tables = &tables()[0].1;
        for host in tracker_hosts() {
            assert!(tables.contains(&format!("\n    {host}\n")), "{host}");
        }
    }

    #[test]
    fn the_cases_agree_with_the_desktop_s_own_tests() {
        let cases: serde_json::Value = serde_json::from_str(&vectors()).unwrap();
        let find = |rule: &str, key: &str, value: &str| {
            cases[rule]
                .as_array()
                .unwrap()
                .iter()
                .find(|case| case[key] == value)
                .unwrap_or_else(|| panic!("{rule} {value}"))
                .clone()
        };
        assert_eq!(
            find("hosts", "host", "github.io")["registrable"],
            Value::Null
        );
        assert_eq!(
            find("hosts", "host", "xn--e1afmkfd.xn--p1ai")["shown_host"],
            "пример.рф"
        );
        assert_eq!(
            find(
                "addresses",
                "address",
                "\u{5C71}\u{305F}\u{D55C}@example.com"
            )["shown_address"],
            "\u{5C71}\u{305F}<U+D55C>@example.com"
        );
        assert_eq!(find("texts", "text", "PayPaI")["brand_named"], "PayPal");
        assert_eq!(
            find("url_hosts", "url", "https://0x7f.1")["host"],
            "127.0.0.1"
        );
        assert_eq!(
            find("url_hosts", "url", "https://[::1]:8080")["host"],
            "[::1]"
        );
        assert_eq!(
            find("url_hosts", "url", "https://exa^mple.org")["parses"],
            false
        );
        let google = find(
            "links",
            "href",
            "https://www.google.com/URL?q=https://evil.example/",
        );
        assert_eq!(google["link"]["host"], "evil.example");
        let titles = find(
            "list_conversations",
            "name",
            "a list naming two brands, one posted",
        );
        assert_eq!(titles["titles"], json!(["gmail.com"]));
    }

    #[test]
    fn the_junk_cases_pin_the_utf_8_tie_order_and_the_quote_rule() {
        let cases: Value = serde_json::from_str(&vectors()).unwrap();
        let scored = |key: &str| {
            cases["junk_scores"]
                .as_array()
                .unwrap()
                .iter()
                .find(|case| case["key"] == key)
                .unwrap()
                .clone()
        };
        assert_eq!(scored("id:below")["judges_junk"], false);
        assert_eq!(scored("id:above")["judges_junk"], true);
        let wide = cases["junk_scores"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["key"] == "id:wide")
            .unwrap();
        let all = wide["tokens"].as_array().unwrap();
        assert!(all.len() > MOST_TOKENS);
        let training = junk_training();
        let filter = full_filter(&training);
        let without = |dropped: &str| {
            let kept: Vec<String> = wide_tokens()
                .into_iter()
                .filter(|token| token != dropped)
                .collect();
            format!("{:.16e}", filter.score(&kept))
        };
        assert_eq!(wide["score"], without(TIE_GOOD));
        assert_ne!(wide["score"], without(TIE_JUNK));
        let text = cases["junk_text"].as_array().unwrap();
        let output = |input: &str| {
            text.iter().find(|case| case["input"] == input).unwrap()["output"].clone()
        };
        assert_eq!(output("<a title=x \"y>z\">w</a>"), " z\">w ");
        assert_eq!(output("<a title = \"y>z\">w</a>"), " w ");
    }
}
