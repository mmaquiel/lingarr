//! Live logs, safe colour spans and text export (01 S8).
use crate::{api::logs, components::*};
use leptos::prelude::*;
use lingarr_types::{enums::LogLevel, logs::LogEntry};
use wasm_bindgen::JsCast;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub class: &'static str,
}
/// Interpret only known colour tags and quoted tokens, rendering all text escaped.
pub fn colour_segments(text: &str) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let next = rest
            .char_indices()
            .find(|(_, c)| matches!(c, '|' | '\''))
            .map(|(i, _)| i)
            .unwrap_or(rest.len());
        if next > 0 {
            out.push(Segment {
                text: rest[..next].into(),
                class: "",
            });
            rest = &rest[next..];
            continue;
        }
        let mut matched = false;
        for (name, class) in [
            ("Green", "text-green-400"),
            ("Red", "text-red-400"),
            ("Orange", "text-orange-400"),
        ] {
            let start = format!("|{name}|");
            let end = format!("|/{name}|");
            if let Some(body) = rest.strip_prefix(&start)
                && let Some(i) = body.find(&end)
            {
                out.push(Segment {
                    text: body[..i].into(),
                    class,
                });
                rest = &body[i + end.len()..];
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        if let Some(body) = rest.strip_prefix('\'')
            && let Some(i) = body.find('\'')
        {
            out.push(Segment {
                text: format!("'{}'", &body[..i]),
                class: "text-sky-400",
            });
            rest = &body[i + 1..];
            continue;
        }
        let size = rest.chars().next().unwrap().len_utf8();
        out.push(Segment {
            text: rest[..size].into(),
            class: "",
        });
        rest = &rest[size..];
    }
    out
}
pub fn matches_level(level: LogLevel, filter: &str) -> bool {
    match filter {
        "information" => level == LogLevel::Information,
        "warning" => level == LogLevel::Warning,
        "error" => matches!(level, LogLevel::Error | LogLevel::Critical),
        _ => true,
    }
}
pub fn append(entries: &mut Vec<LogEntry>, entry: LogEntry) {
    // Reconnect replays the last 100 buffered entries. Do not duplicate them in the viewer.
    if !entries.iter().rev().take(100).any(|e| e == &entry) {
        entries.push(entry);
    }
    if entries.len() > 1000 {
        entries.drain(..entries.len() - 1000);
    }
}
pub fn export_text(entries: &[LogEntry], filter: &str) -> String {
    entries
        .iter()
        .filter(|e| matches_level(e.log_level, filter))
        .map(|e| {
            format!(
                "{} {} [{:?}] {}: {}",
                e.formatted_date,
                e.formatted_time,
                e.log_level,
                e.formatted_source,
                colour_segments(&e.message)
                    .into_iter()
                    .map(|s| s.text)
                    .collect::<String>()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn download(text: &str) -> Result<(), String> {
    let parts = vec![wasm_bindgen::JsValue::from_str(text)]
        .into_iter()
        .collect::<web_sys::js_sys::Array>();
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("text/plain;charset=utf-8");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &options)
        .map_err(|e| format!("Unable to export logs: {e:?}"))?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|e| format!("Unable to export logs: {e:?}"))?;
    let result = (|| {
        let document = web_sys::window()
            .and_then(|w| w.document())
            .ok_or("Document unavailable")?;
        let a = document
            .create_element("a")
            .map_err(|_| "Unable to create download")?
            .dyn_into::<web_sys::HtmlAnchorElement>()
            .map_err(|_| "Unable to create download")?;
        a.set_href(&url);
        a.set_download("lingarr-logs.txt");
        let body = document.body().ok_or("Document body unavailable")?;
        body.append_child(&a)
            .map_err(|_| "Unable to attach download")?;
        a.click();
        a.remove();
        Ok(())
    })();
    // Let the browser begin the download before releasing the URL, including on Safari.
    let _ = set_timeout_with_handle(
        move || {
            let _ = web_sys::Url::revoke_object_url(&url);
        },
        std::time::Duration::from_secs(1),
    );
    result.map_err(str::to_owned)
}

#[component]
pub fn LogsPage() -> impl IntoView {
    let entries = RwSignal::new(Vec::<LogEntry>::new());
    let filter = RwSignal::new("all".to_owned());
    let auto_scroll = RwSignal::new(true);
    let status = RwSignal::new(String::new());
    let error = RwSignal::new(String::new());
    let end = NodeRef::<leptos::html::Div>::new();
    logs::subscribe(
        move |entry| {
            let _ = entries.try_update(|v| append(v, entry));
        },
        move |text| {
            let _ = status.try_set(text.to_owned());
        },
    );
    Effect::new(move |_| {
        entries.track();
        filter.track();
        if auto_scroll.get()
            && let Some(end) = end.get()
        {
            end.scroll_into_view();
        }
    });
    view! { <Card title="Logs"><div class="grid gap-4">
        <p role="status">{move ||status.get()}</p>
        <StatusMessage message=error />
        <div class="flex flex-wrap items-center gap-3">
            <SelectInput label="Level" value=filter options=Signal::derive(||vec![SelectOption::new("all","All"),SelectOption::new("information","Information"),SelectOption::new("warning","Warning"),SelectOption::new("error","Error")]) on_change=move |v|filter.set(v) />
            <Toggle label="Auto-scroll" checked=auto_scroll on_change=move |v|auto_scroll.set(v) />
            <Button on_click=move |_|{if let Err(e)=download(&export_text(&entries.get_untracked(),&filter.get_untracked())) {error.set(e);}}>"Export to text"</Button>
            <Button on_click=move |_|entries.set(Vec::new())>"Clear"</Button>
        </div>
        <div role="log" aria-live="off" class="max-h-[65vh] overflow-auto rounded bg-primary p-3 font-mono text-xs">
            {move ||entries.get().into_iter().filter(|e|matches_level(e.log_level,&filter.get())).map(|e|view! {
                <div class="mb-1 whitespace-pre-wrap break-words">
                    <span class="opacity-60">{format!("{} {} [{:?}] {}: ",e.formatted_date,e.formatted_time,e.log_level,e.formatted_source)}</span>
                    {colour_segments(&e.message).into_iter().map(|s|view! {<span class=s.class>{s.text}</span>}).collect_view()}
                </div>
            }).collect_view()}
            <div node_ref=end></div>
        </div>
        <Show when=move ||entries.with(Vec::is_empty)><p>"Waiting for log entries"</p></Show>
    </div></Card> }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Client, transport::fake};
    // 01 S8: buffered SSE data uses the same decoder/state reducer as the live EventSource.
    #[test]
    fn logs_flow() {
        let data = r#"{"logLevel":"Warning","message":"|Orange|Check|/Orange| 'BASE_PATH'","timestamp":"2026-10-19T00:00:00Z","category":"Lingarr.Settings","formattedTime":"00:00:00","formattedDate":"2026-10-19","formattedSource":"Settings"}"#;
        fake::respond("GET api/logs/stream", 200, &format!("data: {data}\n\n"));
        let body = fake::block_on(Client::new().get_text(logs::STREAM_PATH)).unwrap();
        let mut entries = Vec::new();
        for line in body.lines().filter_map(|l| l.strip_prefix("data: ")) {
            append(&mut entries, logs::decode(line).unwrap());
        }
        append(&mut entries, logs::decode(data).unwrap());
        assert_eq!(entries.len(), 1);
        assert_eq!(fake::lines(), ["GET api/logs/stream"]);
        assert!(matches_level(entries[0].log_level, "warning"));
        assert!(!matches_level(entries[0].log_level, "error"));
        assert!(export_text(&entries, "all").contains("Check 'BASE_PATH'"));
        assert_eq!(logs::RETRY_DELAY.as_secs(), 5);
        entries.clear();
        assert!(entries.is_empty());
    }
    // 01 S8 / 08 Logging: known tags/quoted variables highlight; HTML remains plain text.
    #[test]
    fn colours_and_levels() {
        let segments = colour_segments(
            "|Green|ok|/Green| |Red|bad|/Red| |Orange|warn|/Orange| 'ENV_VAR' <script>",
        );
        assert_eq!(
            segments[0],
            Segment {
                text: "ok".into(),
                class: "text-green-400"
            }
        );
        assert!(segments.iter().any(|s| s.class == "text-red-400"));
        assert!(segments.iter().any(|s| s.class == "text-orange-400"));
        assert!(segments.iter().any(|s| s.class == "text-sky-400"));
        assert!(segments.iter().any(|s| s.text.contains("<script>")));
        assert_eq!(
            colour_segments("|Green|unclosed")
                .into_iter()
                .map(|s| s.text)
                .collect::<String>(),
            "|Green|unclosed"
        );
        assert!(matches_level(LogLevel::Critical, "error"));
        assert!(matches_level(LogLevel::Debug, "all"));
        assert!(!matches_level(LogLevel::Warning, "information"));
    }
}
