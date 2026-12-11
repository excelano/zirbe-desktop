// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::path::Path;

use zirbe_store::{Class, Filter, read_eml};

const USAGE: &str = "usage: junk --inbox <dir> --spam <dir>";
const FOLDS: usize = 10;
const FIRST_THRESHOLD: usize = 80;
const LAST_THRESHOLD: usize = 99;
const INBOX_LIMIT: f64 = 0.5;
const FALLBACK: f64 = 0.99;

struct Sample {
    key: String,
    tokens: Vec<String>,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(inbox), Some(spam)) = (value(&args, "--inbox"), value(&args, "--spam")) else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    let (inbox, inbox_skipped) = load(inbox);
    let (spam, spam_skipped) = load(spam);
    println!(
        "inbox {} (unreadable {inbox_skipped}), spam {} (unreadable {spam_skipped})",
        inbox.len(),
        spam.len()
    );

    let thresholds: Vec<f64> = (FIRST_THRESHOLD..=LAST_THRESHOLD)
        .map(|hundredths| hundredths as f64 / 100.0)
        .collect();
    let mut inbox_marked = vec![0usize; thresholds.len()];
    let mut spam_caught = vec![0usize; thresholds.len()];
    for fold in 0..FOLDS {
        let mut filter = Filter::default();
        for (class, samples) in [(Class::Good, &inbox), (Class::Junk, &spam)] {
            for (index, sample) in samples.iter().enumerate() {
                if index % FOLDS != fold {
                    filter.train(&sample.key, &sample.tokens, class);
                }
            }
        }
        for (samples, marked) in [(&inbox, &mut inbox_marked), (&spam, &mut spam_caught)] {
            for sample in samples
                .iter()
                .enumerate()
                .filter(|(index, _)| index % FOLDS == fold)
                .map(|(_, sample)| sample)
            {
                let score = filter.ready().then(|| filter.score(&sample.tokens));
                for (count, threshold) in marked.iter_mut().zip(&thresholds) {
                    if score.is_some_and(|score| score >= *threshold) {
                        *count += 1;
                    }
                }
            }
        }
    }

    println!("threshold  inbox_marked%  spam_caught%");
    let mut chosen = FALLBACK;
    let mut found = false;
    for (index, threshold) in thresholds.iter().enumerate() {
        let inbox_share = share(inbox_marked[index], inbox.len());
        println!(
            "{threshold:.2}       {inbox_share:>9.2}      {:>9.2}",
            share(spam_caught[index], spam.len())
        );
        if !found && inbox_share <= INBOX_LIMIT {
            chosen = *threshold;
            found = true;
        }
    }
    println!("chosen {chosen:.2}");
}

fn share(count: usize, total: usize) -> f64 {
    100.0 * count as f64 / total.max(1) as f64
}

fn value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let at = args.iter().position(|arg| arg == flag)?;
    args.get(at + 1).map(String::as_str)
}

fn load(dir: &str) -> (Vec<Sample>, usize) {
    let mut paths: Vec<_> = std::fs::read_dir(Path::new(dir))
        .unwrap_or_else(|error| panic!("{dir}: {error}"))
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "eml"))
        .collect();
    paths.sort();
    let mut skipped = 0;
    let mut samples = Vec::new();
    for path in &paths {
        let message = std::fs::read(path).ok().and_then(|raw| read_eml(&raw));
        match message {
            Some(message) => samples.push(Sample {
                key: path.to_string_lossy().into_owned(),
                tokens: message.junk_tokens,
            }),
            None => skipped += 1,
        }
    }
    (samples, skipped)
}
