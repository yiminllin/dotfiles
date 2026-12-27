//! Store location labels, never a second copy of Fish commands.
use anyhow::{bail, Result};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    env, fs,
    io::{self, BufRead, BufWriter, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
use unicode_width::UnicodeWidthChar;

fn key(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn save(file: &Path, location: &str, branch: &str) -> io::Result<()> {
    let mut entry = Vec::new();
    io::stdin().read_to_end(&mut entry)?;
    let Some(command) = command_bytes(&entry) else {
        return Ok(());
    };
    let mut label = location.to_owned();
    if !branch.is_empty() {
        label = format!("{location}:{branch}");
    } else if let Ok(home) = env::var("HOME") {
        if location == home || location.starts_with(&format!("{home}/")) {
            label.replace_range(..home.len(), "~");
        }
    }
    let label = label.replace(char::is_control, "?");
    let row = format!("{}\t{label}\t{}\n", key(&entry), key(command));
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(file)?
        .write_all(row.as_bytes())
}

fn command_bytes(entry: &[u8]) -> Option<&[u8]> {
    let tab = entry.iter().position(|&c| c == b'\t')?;
    Some(&entry[tab + 1..])
}

fn shorten(label: &str) -> String {
    fn take(chars: impl Iterator<Item = char>, mut cells: usize) -> String {
        chars
            .take_while(|c| match cells.checked_sub(c.width().unwrap_or(0)) {
                Some(left) => {
                    cells = left;
                    true
                }
                None => false,
            })
            .collect()
    }
    if label.chars().map(|c| c.width().unwrap_or(0)).sum::<usize>() <= 30 {
        return label.to_owned();
    }
    let end = take(label.chars().rev(), 10);
    format!(
        "{}…{}",
        take(label.chars(), 19),
        end.chars().rev().collect::<String>()
    )
}

fn show(file: &Path, width: usize) -> io::Result<()> {
    let bytes = fs::read(file).unwrap_or_default();
    let log = String::from_utf8_lossy(&bytes);
    let mut latest = HashMap::new();
    let mut locations = HashMap::<_, Vec<_>>::new();
    for line in log.lines() {
        let mut fields = line.split('\t');
        let (Some(entry), Some(label)) = (fields.next(), fields.next()) else {
            continue;
        };
        latest.insert(entry, label);
        // Older records have no command digest.
        if let Some(command) = fields.next() {
            let labels = locations.entry(command).or_default();
            if !labels.contains(&label) {
                labels.push(label);
            }
        }
    }
    let mut out = BufWriter::new(io::stdout().lock());
    let gap = " ".repeat(width.min(u16::MAX as usize));
    for entry in io::stdin().lock().split(0) {
        let entry = entry?;
        let Some(command) = command_bytes(&entry) else {
            continue;
        };
        let first = latest
            .get(key(&entry).as_str())
            .copied()
            .unwrap_or("unknown");
        let others = locations
            .get(key(command).as_str())
            .into_iter()
            .flatten()
            .copied()
            .filter(|&l| l != first);
        for label in std::iter::once(first).chain(others) {
            // fzf pins the first field on the right. Keep the original command intact for recall.
            write!(out, "\x1b[2m{}\x1b[0m\t{label}\t", shorten(label))?;
            for &c in command {
                out.write_all(&[if matches!(c, b'\t' | b'\n') { b' ' } else { c }])?;
            }
            write!(out, "{gap}\t")?;
            out.write_all(command)?;
            out.write_all(&[0])?;
        }
    }
    out.flush()
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let result = match args.as_slice() {
        [file, location, branch] => save(Path::new(file), location, branch),
        [file, width] => show(Path::new(file), width.parse()?),
        _ => bail!("expected FILE WIDTH or FILE LOCATION BRANCH"),
    };
    if let Err(error) = result {
        if error.kind() != io::ErrorKind::BrokenPipe {
            return Err(error.into());
        }
    }
    Ok(())
}
