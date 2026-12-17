use std::{io, os::unix::net::UnixDatagram, path::Path, sync::OnceLock, time::Duration};

#[cfg(not(test))]
pub const JOURNAL_SOCKET: &str = "/run/systemd/journal/socket";
const IDENTIFIER: &str = "bunker";
const TOPIC_FIELD: &str = "BUNKER_TOPIC";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Error,
}

impl Level {
    fn priority(self) -> &'static str {
        match self {
            Level::Info => "6",
            Level::Error => "3",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Level::Info => "info",
            Level::Error => "error",
        }
    }
}

pub fn backup_outcome(target: &str, level: Level, summary: &str, body: Option<&str>) {
    let topic = format!("backups/{target}");
    let message = format_message(summary, body);
    #[cfg(test)]
    let _ = &message;
    #[cfg(test)]
    eprintln!("[{}] {topic}: {summary}", level.label());
    #[cfg(not(test))]
    write_to(Path::new(JOURNAL_SOCKET), level, &topic, summary, &message);
}

pub fn format_message(summary: &str, body: Option<&str>) -> String {
    match body.map(str::trim).filter(|text| !text.is_empty()) {
        Some(body) => format!("{summary}\n\n{body}"),
        None => summary.to_owned(),
    }
}

fn write_to(socket: &Path, level: Level, topic: &str, summary: &str, message: &str) {
    let disabled = std::env::var_os("BUNKER_NO_JOURNAL").is_some();
    let payload = encode_entry(level, topic, message);
    let sent = !disabled && socket.exists() && send_datagram(socket, &payload).is_ok();
    if sent {
        if !running_under_journal() {
            match level {
                Level::Info => println!("{summary}"),
                Level::Error => eprintln!("Error: {summary}"),
            }
        }
    } else {
        eprintln!("[{}] {topic}: {summary}", level.label());
    }
}

fn send_datagram(socket: &Path, payload: &[u8]) -> io::Result<()> {
    UnixDatagram::unbound()?.send_to(payload, socket)?;
    Ok(())
}

fn running_under_journal() -> bool {
    static UNDER_JOURNAL: OnceLock<bool> = OnceLock::new();
    *UNDER_JOURNAL.get_or_init(|| {
        let Some(stream) = std::env::var_os("JOURNAL_STREAM") else {
            return false;
        };
        let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
        if unsafe { libc::fstat(2, stat.as_mut_ptr()) } != 0 {
            return false;
        }
        let stat = unsafe { stat.assume_init() };
        stream.to_str() == Some(&format!("{}:{}", stat.st_dev, stat.st_ino))
    })
}

pub fn encode_entry(level: Level, topic: &str, message: &str) -> Vec<u8> {
    let mut entry = Vec::new();
    append_field(&mut entry, "PRIORITY", level.priority());
    append_field(&mut entry, "SYSLOG_IDENTIFIER", IDENTIFIER);
    append_field(&mut entry, TOPIC_FIELD, topic);
    append_field(&mut entry, "MESSAGE", message);
    entry
}

fn append_field(entry: &mut Vec<u8>, name: &str, value: &str) {
    entry.extend_from_slice(name.as_bytes());
    if value.contains('\n') {
        entry.push(b'\n');
        entry.extend_from_slice(&(value.len() as u64).to_le_bytes());
    } else {
        entry.push(b'=');
    }
    entry.extend_from_slice(value.as_bytes());
    entry.push(b'\n');
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

pub fn format_duration(duration: Duration) -> String {
    let total_secs = duration.as_secs();
    if total_secs >= 60 {
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{mins}m{secs:02}s")
    } else {
        format!("{:.1}s", duration.as_secs_f64())
    }
}

#[cfg(test)]
#[path = "../tests/report.rs"]
mod tests;
