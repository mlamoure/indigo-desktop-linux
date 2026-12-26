use anyhow::{Context, Result};
use jiff::civil::{DateTime, Time};
use std::{
    collections::BTreeSet,
    fs,
    io::ErrorKind,
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};
use unicode_width::UnicodeWidthStr;

fn fields(line: &str) -> (&str, &str, &str) {
    let mut parts = line.splitn(3, "  ");
    match (parts.next(), parts.next(), parts.next()) {
        (Some(time), Some(source), Some(message)) => (time, source, message),
        _ => ("", "", line),
    }
}

/// Fold severity variants into the same plugin without altering the displayed line.
pub fn source(line: &str) -> &str {
    let name = fields(line).1.trim();
    if name.is_empty() {
        return "Unlabeled";
    }
    for suffix in [" Error", " Warning", " Debug"] {
        if let Some(plugin) = name.strip_suffix(suffix) {
            return plugin.trim_end();
        }
    }
    name
}

#[derive(Default, Clone)]
pub struct SourceFilter {
    pub only: Option<String>,
    pub hidden: BTreeSet<String>,
}

impl SourceFilter {
    pub fn allows(&self, line: &str) -> bool {
        let name = source(line);
        self.only.as_deref().is_none_or(|only| only == name) && !self.hidden.contains(name)
    }
}

fn mini_log_path() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .context("Missing configuration directory")?;
    Ok(base.join("indigo-desktop").join("mini-log.json"))
}

pub fn load_hidden() -> Result<BTreeSet<String>> {
    match fs::read(mini_log_path()?) {
        Ok(bytes) => serde_json::from_slice(&bytes).context("Invalid mini-log exclusions"),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(error) => Err(error).context("Could not read mini-log exclusions"),
    }
}

pub fn save_hidden(hidden: &BTreeSet<String>) -> Result<()> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let path = mini_log_path()?;
    let dir = path.parent().context("Invalid mini-log location")?;
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(
        ".mini-log-{}-{}.tmp",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    let result = (|| -> Result<()> {
        serde_json::to_writer(&mut file, hidden)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result.context("Could not save mini-log exclusions")
}

/// Indigo reports server wall time without a zone. Keep it on that clock.
fn heading(stamp: &str) -> String {
    if let Ok(date) = stamp.parse::<DateTime>() {
        date.strftime("%b %-d, %Y at %-I:%M:%S %p").to_string()
    } else if let Ok(time) = stamp.parse::<Time>() {
        time.strftime("%-I:%M:%S %p").to_string()
    } else {
        stamp.to_owned()
    }
}

/// Group consecutive events by displayed second. Search the original entry as
/// well as its heading so precise timestamps still work when troubleshooting.
pub fn render_log<'a>(
    lines: impl Iterator<Item = &'a str>,
    query: &str,
    warnings: bool,
) -> (String, usize) {
    let mut rows = Vec::new();
    let mut source_width = 0;
    for line in lines {
        let (stamp, source, message) = fields(line);
        let title = heading(stamp);
        if warnings || !query.is_empty() {
            let raw = line.to_lowercase();
            if warnings
                && !["warn", "error", "failed"]
                    .iter()
                    .any(|word| raw.contains(word))
            {
                continue;
            }
            if !raw.contains(query) && !title.to_lowercase().contains(query) {
                continue;
            }
        }
        source_width = source_width.max(source.width());
        rows.push((title, source, message));
    }
    let indent = " ".repeat(source_width + 5);
    let mut text = String::new();
    let mut previous = "";
    for (title, source, message) in &rows {
        if !text.is_empty() {
            text.push('\n');
        }
        if !title.is_empty() && title != previous {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(title);
            text.push('\n');
        }
        previous = title;
        text.push_str("   ");
        let padding = if source.is_empty() {
            ""
        } else {
            text.push_str(source);
            &indent[..source_width + 2 - source.width()]
        };
        text.push_str(padding);
        for (i, line) in message.split('\n').enumerate() {
            if i > 0 {
                text.push('\n');
                text.push_str(if source.is_empty() { "   " } else { &indent });
            }
            text.push_str(line);
        }
    }
    (text, rows.len())
}

/// GPUI scrolls down with a negative offset. Use measured heights so wrapped
/// messages count, allowing one pixel for fractional display scaling.
pub fn follows_tail(content: f64, viewport: f64, offset: f64, selecting: bool) -> bool {
    !selecting && content + offset <= viewport + 1.0
}
