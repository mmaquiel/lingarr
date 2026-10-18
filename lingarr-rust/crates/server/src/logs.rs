//! 08 §Logging: raw colour tags are preserved for the Logs page.
use chrono::{Duration, Utc};
use lingarr_types::{enums::LogLevel, logs::LogEntry};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use tokio::sync::broadcast;
use tracing::{
    Event, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::{Layer, layer::Context};

#[derive(Clone)]
pub struct LogBuffer {
    inner: Arc<Mutex<Inner>>,
}
struct Inner {
    entries: VecDeque<LogEntry>,
    sender: broadcast::Sender<LogEntry>,
}
impl Default for LogBuffer {
    fn default() -> Self {
        let (sender, _) = broadcast::channel(1000);
        Self {
            inner: Arc::new(Mutex::new(Inner {
                entries: VecDeque::new(),
                sender,
            })),
        }
    }
}
fn prune(entries: &mut VecDeque<LogEntry>) {
    let cutoff = Utc::now() - Duration::hours(24);
    while entries.front().is_some_and(|e| e.timestamp < cutoff) {
        entries.pop_front();
    }
    while entries.len() > 1000 {
        entries.pop_front();
    }
}
impl LogBuffer {
    pub fn push(&self, entry: LogEntry) {
        let mut inner = self.inner.lock().expect("log buffer");
        inner.entries.push_back(entry.clone());
        prune(&mut inner.entries);
        let _ = inner.sender.send(entry);
    }
    // Snapshot and subscription share the publisher's lock: no gap or duplicates.
    pub fn subscribe(&self) -> (VecDeque<LogEntry>, broadcast::Receiver<LogEntry>) {
        let mut inner = self.inner.lock().expect("log buffer");
        prune(&mut inner.entries);
        (
            inner
                .entries
                .iter()
                .skip(inner.entries.len().saturating_sub(100))
                .cloned()
                .collect(),
            inner.sender.subscribe(),
        )
    }
}
#[derive(Clone)]
pub struct LogLayer(pub LogBuffer);
#[derive(Default)]
struct Fields {
    message: String,
    exception: String,
    other: Vec<String>,
}
impl Visit for Fields {
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "message" => self.message = value.into(),
            "error" | "exception" => self.exception = value.into(),
            _ => self.other.push(format!("{}={value}", field.name())),
        }
    }
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.record_str(field, &format!("{value:?}"));
    }
}
/// Last segment of a `::` (Rust module path) or `.` (legacy category) target.
fn formatted_source(category: &str) -> &str {
    category.rsplit([':', '.']).next().unwrap_or(category)
}
impl<S: Subscriber> Layer<S> for LogLayer {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        if !fields.other.is_empty() {
            fields
                .message
                .push_str(&format!(" {}", fields.other.join(" ")));
        }
        if !fields.exception.is_empty() {
            fields
                .message
                .push_str(&format!("\nException: {}", fields.exception));
        }
        let timestamp = Utc::now();
        let category = event.metadata().target().to_owned();
        let log_level = match *event.metadata().level() {
            tracing::Level::TRACE => LogLevel::Trace,
            tracing::Level::DEBUG => LogLevel::Debug,
            tracing::Level::INFO => LogLevel::Information,
            tracing::Level::WARN => LogLevel::Warning,
            tracing::Level::ERROR => LogLevel::Error,
        };
        self.0.push(LogEntry {
            log_level,
            message: fields.message,
            timestamp,
            formatted_time: timestamp.format("%H:%M:%S").to_string(),
            formatted_date: timestamp.format("%Y-%m-%d").to_string(),
            formatted_source: formatted_source(&category).to_owned(),
            category,
        });
    }
}

/// Translate the legacy UI colour tags only on the console sink.
#[derive(Clone, Copy)]
pub struct ColourWriter;
pub struct Console(std::io::Stdout);
impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for ColourWriter {
    type Writer = Console;
    fn make_writer(&'a self) -> Self::Writer {
        Console(std::io::stdout())
    }
}
impl std::io::Write for Console {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let text = String::from_utf8_lossy(bytes);
        let text = text
            .replace("|Green|", "\x1b[32m")
            .replace("|Red|", "\x1b[31m")
            .replace("|Orange|", "\x1b[33m")
            .replace("|/Green|", "\x1b[0m")
            .replace("|/Red|", "\x1b[0m")
            .replace("|/Orange|", "\x1b[0m");
        self.0.write_all(text.as_bytes())?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // 08 §Logging: enforce both ring limits even when the stream has no clients.
    #[test]
    fn bounded_by_count_and_age() {
        let logs = LogBuffer::default();
        let subscriber = tracing_subscriber::registry().with(LogLayer(logs.clone()));
        use tracing_subscriber::layer::SubscriberExt;
        tracing::subscriber::with_default(subscriber, || {
            for n in 0..1100 {
                tracing::info!("entry {n}");
            }
        });
        assert_eq!(logs.inner.lock().unwrap().entries.len(), 1000);
        let (recent, _) = logs.subscribe();
        assert_eq!(recent.len(), 100);
        let mut old = recent.front().unwrap().clone();
        old.timestamp = Utc::now() - Duration::hours(25);
        let mut inner = logs.inner.lock().unwrap();
        inner.entries.clear();
        inner.entries.push_back(old);
        drop(inner);
        assert!(logs.subscribe().0.is_empty());
    }
    // 02 §Logs: formattedSource is the last segment of the category.
    #[test]
    fn formatted_source_takes_last_segment() {
        for (category, source) in [
            ("lingarr_server::api::settings", "settings"),
            ("Lingarr.Server.Services.SettingService", "SettingService"),
            ("lingarr_server", "lingarr_server"),
        ] {
            assert_eq!(formatted_source(category), source);
        }
    }
}
