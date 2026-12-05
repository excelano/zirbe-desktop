// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::HashSet;
use std::path::Path;

use zirbe_store::{Account, BRANDS, Judge, Message, Targets, Warning, registrable};

const USAGE: &str =
    "usage: signals --me <address> --inbox <dir> [--sent <dir>] [--sent-limit 300] [--spam <dir>]";
const KINDS: [&str; 6] = [
    "Brand",
    "Invisible",
    "Address in name",
    "Fake reply",
    "Look-alike",
    "Mixed script",
];
const EXAMPLES: usize = 10;

struct Options {
    me: String,
    inbox: String,
    sent: Option<String>,
    sent_limit: usize,
    spam: Option<String>,
}

fn main() {
    let options = options().unwrap_or_else(|| {
        eprintln!("{USAGE}");
        std::process::exit(2);
    });
    let account = Account {
        address: options.me.clone(),
        ..Account::default()
    };
    let mut sent = options
        .sent
        .as_deref()
        .map(|dir| load(dir, "Sent"))
        .unwrap_or_default();
    sent.sort_by_key(|message| std::cmp::Reverse(message.date));
    sent.truncate(options.sent_limit);
    let written_to: HashSet<String> = sent
        .iter()
        .flat_map(|message| message.to.iter().chain(&message.cc))
        .map(|person| person.address.to_lowercase())
        .collect();
    println!(
        "sent: {} messages, {} addresses written to",
        sent.len(),
        written_to.len()
    );
    let mut targets: Vec<String> = std::iter::once(options.me.as_str())
        .chain(written_to.iter().map(String::as_str))
        .filter_map(|address| registrable(address.rsplit_once('@')?.1))
        .chain(
            BRANDS
                .iter()
                .flat_map(|brand| brand.domains.iter().map(|domain| domain.to_string())),
        )
        .collect();
    targets.sort();
    targets.dedup();
    println!("targets: {} domains", targets.len());
    let targets = Targets::new(targets);
    let nobody = |_: &str| false;
    let own = |address: &str| account.owns(address);
    let mine = |message: &Message| {
        message.mailbox == "Sent"
            && message
                .from
                .as_ref()
                .is_some_and(|from| account.owns(&from.address))
    };
    let judge = Judge::new(&nobody, &own, &mine, &written_to, &targets);
    let folders = [
        ("inbox", Some(options.inbox.as_str()), "INBOX"),
        ("spam", options.spam.as_deref(), "Junk"),
    ];
    for (label, dir, mailbox) in folders {
        if let Some(dir) = dir {
            measure(label, load(dir, mailbox), &sent, &account, &judge);
        }
    }
}

fn options() -> Option<Options> {
    let mut arguments = std::env::args().skip(1);
    let (mut me, mut inbox, mut sent, mut sent_limit, mut spam) = (None, None, None, 300, None);
    while let Some(flag) = arguments.next() {
        let value = arguments.next()?;
        match flag.as_str() {
            "--me" => me = Some(value),
            "--inbox" => inbox = Some(value),
            "--sent" => sent = Some(value),
            "--sent-limit" => sent_limit = value.parse().ok()?,
            "--spam" => spam = Some(value),
            _ => return None,
        }
    }
    Some(Options {
        me: me?,
        inbox: inbox?,
        sent,
        sent_limit,
        spam,
    })
}

fn load(dir: &str, mailbox: &str) -> Vec<Message> {
    let mut paths: Vec<_> = std::fs::read_dir(Path::new(dir))
        .unwrap_or_else(|error| panic!("{dir}: {error}"))
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "eml"))
        .collect();
    paths.sort();
    paths
        .iter()
        .filter_map(|path| zirbe_store::read_eml(&std::fs::read(path).ok()?))
        .zip(1..)
        .map(|(mut message, uid)| {
            message.mailbox = mailbox.to_string();
            message.uid = uid;
            message
        })
        .collect()
}

fn measure(
    label: &str,
    messages: Vec<Message>,
    sent: &[Message],
    account: &Account,
    judge: &Judge,
) {
    let mailbox = messages.first().map(|message| message.mailbox.clone());
    let total = messages.len();
    let window = sent.iter().map(|message| message.date).min();
    let held = window.map(|start| {
        messages
            .iter()
            .filter(|message| message.date >= start)
            .count()
    });
    let mut all = messages;
    all.extend(sent.iter().cloned());
    let mut judged: HashSet<u32> = HashSet::new();
    let mut found: Vec<Vec<&Message>> = vec![Vec::new(); KINDS.len()];
    let conversations = zirbe_store::thread(all, account);
    for conversation in &conversations {
        let warned = zirbe_store::warnings(conversation, judge);
        for (message, warnings) in conversation.messages.iter().zip(warned) {
            if Some(&message.mailbox) != mailbox.as_ref() || !judged.insert(message.uid) {
                continue;
            }
            for warning in warnings {
                found[kind(&warning)].push(message);
            }
        }
    }
    println!("\n{label}: {total} messages");
    for (name, messages) in KINDS.iter().zip(&mut found) {
        let rate = 100.0 * messages.len() as f64 / total.max(1) as f64;
        println!("  {name}: {} ({rate:.2}%)", messages.len());
        if let (Some(start), Some(held)) = (window, held) {
            let within = messages
                .iter()
                .filter(|message| message.date >= start)
                .count();
            let rate = 100.0 * within as f64 / held.max(1) as f64;
            println!("    within the sent window: {within} of {held} ({rate:.2}%)");
        }
        messages.sort_by_key(|message| std::cmp::Reverse(message.date));
        for message in messages.iter().take(EXAMPLES) {
            let from = message.from.as_ref().map_or(String::new(), |from| {
                zirbe_store::visible(&match &from.name {
                    Some(name) => format!("{name} <{}>", from.address),
                    None => from.address.clone(),
                })
            });
            println!(
                "    {}  {from}  {}",
                message.date.format("%Y-%m-%d"),
                zirbe_store::visible(&message.subject)
            );
        }
    }
}

fn kind(warning: &Warning) -> usize {
    match warning {
        Warning::Brand { .. } => 0,
        Warning::Invisible => 1,
        Warning::AddressInName { .. } => 2,
        Warning::FakeReply => 3,
        Warning::LookAlike { .. } => 4,
        Warning::MixedScript { .. } => 5,
    }
}
