//! Translation detail `/translations/:id` (01 T4).

use super::common::{
    LanguageBadge, ProgressBar, StatusBadge, clamp_progress, format_date_time, format_time,
};
use crate::api::translations;
use crate::base::href;
use crate::components::{Card, ErrorState, Icon, IconKind, Loading};
use crate::events::use_events;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::use_params_map;
use lingarr_types::enums::TranslationStatus;
use lingarr_types::events::{Event, LineTranslated, RequestProgress, Topic};
use lingarr_types::requests::{TranslationRequestDetail, TranslationRequestLine};

/// What the page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailState {
    Loading,
    NotFound,
    Error(String),
    Loaded(Box<TranslationRequestDetail>),
}

/// 01 T4 / 03: a `RequestProgress` for this request sets status and progress; completion
/// time, error text and stack trace only when the event has them (as the original).
pub fn apply_progress(detail: &mut TranslationRequestDetail, p: &RequestProgress) -> bool {
    if p.id != detail.id {
        return false;
    }
    detail.status = p.status;
    detail.progress = p.progress;
    if p.completed_at.is_some() {
        detail.completed_at = p.completed_at;
    }
    if p.error_message.is_some() {
        detail.error_message.clone_from(&p.error_message);
    }
    if p.stack_trace.is_some() {
        detail.stack_trace.clone_from(&p.stack_trace);
    }
    true
}

/// 01 T4 / 03: a `LineTranslated` for this request is appended in arrival order. A line
/// whose position is already listed (a batch re-sent after a resume) replaces it and
/// becomes the newest.
pub fn apply_line(detail: &mut TranslationRequestDetail, line: &LineTranslated) -> bool {
    if line.id != detail.id {
        return false;
    }
    detail.lines.retain(|l| l.position != line.position);
    detail.lines.push(TranslationRequestLine {
        position: line.position,
        source: line.source.clone(),
        target: line.target.clone(),
        service: line.service.clone(),
        start_time: line.start_time,
        end_time: line.end_time,
    });
    true
}

/// 01 T4: the lines newest first, each with its highlight (the latest two rows).
pub fn display_lines(lines: &[TranslationRequestLine]) -> Vec<(TranslationRequestLine, u8)> {
    lines
        .iter()
        .rev()
        .enumerate()
        .map(|(i, l)| (l.clone(), if i < 2 { 2 - i as u8 } else { 0 }))
        .collect()
}

/// 01 T4: the progress shown: 100 when Completed, the live value while InProgress (once
/// above 0), nothing otherwise.
pub fn display_progress(status: TranslationStatus, progress: i32) -> Option<i32> {
    match status {
        TranslationStatus::Completed => Some(100),
        TranslationStatus::InProgress if progress > 0 => Some(clamp_progress(progress)),
        _ => None,
    }
}

/// The detail page's state and flows.
#[derive(Debug, Clone, Copy)]
pub struct RequestDetail {
    id: Option<i32>,
    pub state: RwSignal<DetailState>,
}

impl RequestDetail {
    /// `id` is the route parameter; one that isn't a number is "Not Found".
    pub fn new(id: Option<i32>) -> Self {
        Self {
            id,
            state: RwSignal::new(DetailState::Loading),
        }
    }

    /// `GET /api/translationRequest/{id}`; 404 → "Not Found". A reload (reconnect) keeps
    /// the shown detail if it fails.
    pub async fn load(self) {
        let Some(id) = self.id else {
            self.state.set(DetailState::NotFound);
            return;
        };
        let state = match translations::get(id).await {
            Ok(detail) => DetailState::Loaded(Box::new(detail)),
            Err(e) if e.is_not_found() => DetailState::NotFound,
            Err(e) => {
                if matches!(self.state.get_untracked(), DetailState::Loaded(_)) {
                    return;
                }
                DetailState::Error(e.message().to_owned())
            }
        };
        self.state.set(state);
    }

    /// The page's event subscriber: progress and lines of this request only (03).
    pub fn apply_event(&self, event: &Event) {
        let changed = self.state.with_untracked(|s| match (s, event) {
            (DetailState::Loaded(d), Event::RequestProgress(p)) => p.id == d.id,
            (DetailState::Loaded(d), Event::LineTranslated(l)) => l.id == d.id,
            _ => false,
        });
        if !changed {
            return;
        }
        self.state.update(|s| {
            if let DetailState::Loaded(d) = s {
                match event {
                    Event::RequestProgress(p) => {
                        apply_progress(d, p);
                    }
                    Event::LineTranslated(l) => {
                        apply_line(d, l);
                    }
                    _ => {}
                }
            }
        });
    }
}

#[component]
pub fn TranslationDetailPage() -> impl IntoView {
    let params = use_params_map();
    let id = params.with_untracked(|p| p.get("id").and_then(|v| v.parse::<i32>().ok()));
    let page = RequestDetail::new(id);
    let events = use_events();

    spawn_local(page.load());
    events.subscribe(&[Topic::TranslationRequests], move |e| page.apply_event(e));
    // 01 G3 / 03 §Reconnect: no replay, so reload on every open.
    events.on_reconnect(move || spawn_local(page.load()));

    view! {
        <div class="flex w-full flex-col gap-4 p-4">
            <div>
                <a
                    href=href("/translations")
                    class="inline-flex items-center gap-1 rounded-md px-2 py-1 text-sm hover:bg-accent/10"
                >
                    <Icon kind=IconKind::ChevronLeft />
                    "Translations"
                </a>
            </div>
            {move || match page.state.get() {
                DetailState::Loading => view! { <Loading /> }.into_any(),
                DetailState::NotFound => view! {
                    <p class="py-12 text-center opacity-50">"Not Found"</p>
                }
                .into_any(),
                DetailState::Error(message) => view! {
                    <ErrorState
                        message=message
                        on_retry=Callback::new(move |()| spawn_local(page.load()))
                    />
                }
                .into_any(),
                DetailState::Loaded(detail) => view! { <DetailView detail=*detail /> }.into_any(),
            }}
        </div>
    }
}

#[component]
fn Field(#[prop(into)] label: String, children: Children) -> impl IntoView {
    view! {
        <div>
            <span class="text-sm font-semibold">{label}</span>
            <div class="mt-1 text-sm">{children()}</div>
        </div>
    }
}

#[component]
fn DetailView(detail: TranslationRequestDetail) -> impl IntoView {
    let progress = display_progress(detail.status, detail.progress);
    let lines = display_lines(&detail.lines);
    let error = detail.error_message.clone().map(|message| {
        let stack = detail.stack_trace.clone().map(|trace| {
            view! {
                <details class="mt-3">
                    <summary class="cursor-pointer text-sm text-red-400/70 hover:text-red-400">
                        "Stack trace"
                    </summary>
                    <pre class="mt-2 whitespace-pre-wrap break-all rounded bg-black/30 p-3 text-xs text-red-300/80">
                        {trace}
                    </pre>
                </details>
            }
        });
        view! {
            <div class="mt-4 rounded-md border border-red-700/50 bg-red-900/20 p-4">
                <div class="text-sm text-red-400">{message}</div>
                {stack}
            </div>
        }
    });

    view! {
        <Card title=detail.title.clone()>
            <div class="grid grid-cols-2 gap-x-6 gap-y-3 md:grid-cols-4">
                <Field label="Status"><StatusBadge status=detail.status /></Field>
                <Field label="Source"><LanguageBadge code=detail.source_language.clone() /></Field>
                <Field label="Target"><LanguageBadge code=detail.target_language.clone() /></Field>
                <Field label="Media Type">{format!("{:?}", detail.media_type)}</Field>
                <Field label="Created At">{format_date_time(detail.created_at)}</Field>
                {detail.completed_at.map(|t| view! {
                    <Field label="Completed">{format_date_time(t)}</Field>
                })}
                {detail.subtitle_to_translate.clone().map(|path| view! {
                    <div class="col-span-2">
                        <Field label="Subtitle Path"><span class="break-all">{path}</span></Field>
                    </div>
                })}
            </div>
            {error}
            {progress.map(|p| view! {
                <div class="mt-4 flex items-center gap-3">
                    <ProgressBar progress=p />
                    <span class="shrink-0 text-sm font-medium">{format!("{p}%")}</span>
                </div>
            })}
        </Card>
        {(!lines.is_empty()).then(|| view! {
            <Card title="Translated Lines">
                <div class="max-h-96 overflow-y-auto">
                    <table class="w-full border-collapse text-left text-sm [&_td]:px-2 [&_td]:py-2 [&_th]:px-2 [&_th]:py-2">
                        <thead class="border-b border-accent">
                            <tr>
                                <th class="w-12">"#"</th>
                                <th class="w-32">"Start"</th>
                                <th class="w-32">"End"</th>
                                <th>"Source"</th>
                                <th>"Target"</th>
                                <th class="w-28">"Service"</th>
                            </tr>
                        </thead>
                        <tbody>
                            {lines.into_iter().map(|(line, highlight)| {
                                let class = match highlight {
                                    2 => "border-b border-accent/30 bg-accent/20 transition-colors",
                                    1 => "border-b border-accent/30 bg-accent/10 transition-colors",
                                    _ => "border-b border-accent/30 transition-colors",
                                };
                                view! {
                                    <tr class=class>
                                        <td class="text-xs">{line.position}</td>
                                        <td class="font-mono">{format_time(line.start_time)}</td>
                                        <td class="font-mono">{format_time(line.end_time)}</td>
                                        <td>{line.source}</td>
                                        <td>{line.target}</td>
                                        <td class="truncate text-xs opacity-70">
                                            {line.service.unwrap_or_else(|| "unknown".to_owned())}
                                        </td>
                                    </tr>
                                }
                            }).collect_view()}
                        </tbody>
                    </table>
                </div>
            </Card>
        })}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::transport::fake;
    use crate::events::decode;

    /// The detail of request 3 from the contract fixture (05-translation), timestamps filled in.
    const DETAIL: &str = r#"{"createdAt":"2024-01-01T08:00:00Z","events":[{"createdAt":"2024-01-01T08:00:00Z","id":5,"status":"Pending"}],"id":3,"jobId":"j3","lines":[
        {"position":1,"source":"[hold] We need to go deeper.","target":"[Dutch] [hold] We need to go deeper.","service":"localai","startTime":1000,"endTime":3500}
    ],"mediaId":1,"mediaType":"Movie","progress":0,"sourceLanguage":"en","status":"InProgress","subtitleToTranslate":"/movies/Inception (2010)/Inception.2010.en.srt","targetLanguage":"nl","title":"Inception","updatedAt":"2024-01-01T08:00:00Z"}"#;

    fn loaded() -> RequestDetail {
        fake::set_location("/translations/3");
        fake::respond("GET api/translationRequest/3", 200, DETAIL);
        let page = RequestDetail::new(Some(3));
        fake::block_on(page.load());
        page
    }

    fn detail(page: &RequestDetail) -> TranslationRequestDetail {
        match page.state.get_untracked() {
            DetailState::Loaded(d) => *d,
            other => panic!("not loaded: {other:?}"),
        }
    }

    fn line(id: i32, position: i32) -> Event {
        decode(
            "LineTranslated",
            &format!(
                r#"{{"id":{id},"position":{position},"source":"s{position}","target":"t{position}","service":"localai","startTime":{},"endTime":null,"matchedSource":null,"matchedTarget":null,"tier":null}}"#,
                position * 1000
            ),
        )
        .unwrap()
    }

    // 01 T4: GET by id; live lines newest first with the latest two highlighted; progress
    // and lines of other requests are ignored; Completed shows 100 %.
    #[test]
    fn t4_detail_live() {
        let page = loaded();
        assert_eq!(fake::lines(), ["GET api/translationRequest/3"]);
        let d = detail(&page);
        assert_eq!(d.lines.len(), 1);
        assert_eq!(display_progress(d.status, d.progress), None);

        page.apply_event(&line(3, 2));
        page.apply_event(&line(3, 3));
        page.apply_event(&line(4, 9)); // another request
        page.apply_event(
            &decode(
                "RequestProgress",
                r#"{"id":3,"progress":67,"status":"InProgress"}"#,
            )
            .unwrap(),
        );
        page.apply_event(
            &decode(
                "RequestProgress",
                r#"{"id":4,"progress":0,"status":"Cancelled"}"#,
            )
            .unwrap(),
        );

        let d = detail(&page);
        let shown: Vec<(i32, u8)> = display_lines(&d.lines)
            .into_iter()
            .map(|(l, h)| (l.position, h))
            .collect();
        assert_eq!(shown, [(3, 2), (2, 1), (1, 0)]);
        assert_eq!(d.status, TranslationStatus::InProgress);
        assert_eq!(display_progress(d.status, d.progress), Some(67));
        let newest = &display_lines(&d.lines)[0].0;
        assert_eq!(format_time(newest.start_time), "00:00:03.000");
        assert_eq!(format_time(newest.end_time), "-");

        page.apply_event(&decode(
            "RequestProgress",
            r#"{"id":3,"completedAt":"2024-01-01T08:05:00Z","progress":0,"status":"Completed"}"#,
        ).unwrap());
        let d = detail(&page);
        assert_eq!(d.status, TranslationStatus::Completed);
        assert!(d.completed_at.is_some());
        assert_eq!(display_progress(d.status, d.progress), Some(100));
    }

    // 01 T4: a re-sent position replaces its line and becomes the newest.
    #[test]
    fn t4_repeated_position_replaces_line() {
        let page = loaded();
        page.apply_event(&line(3, 2));
        page.apply_event(&line(3, 1));
        let d = detail(&page);
        let positions: Vec<i32> = display_lines(&d.lines)
            .iter()
            .map(|(l, _)| l.position)
            .collect();
        assert_eq!(positions, [1, 2]);
    }

    // 01 T4: "Not Found" on 404 and for a non-numeric id (no call); other errors show the
    // message, and a failed reload keeps the loaded detail.
    #[test]
    fn t4_not_found_and_errors() {
        fake::set_location("/translations/9999");
        fake::respond(
            "GET api/translationRequest/9999",
            404,
            r#"{"status":404,"title":"Not Found"}"#,
        );
        let page = RequestDetail::new(Some(9999));
        fake::block_on(page.load());
        assert_eq!(page.state.get_untracked(), DetailState::NotFound);

        let page = RequestDetail::new(None);
        fake::block_on(page.load());
        assert_eq!(page.state.get_untracked(), DetailState::NotFound);
        assert_eq!(fake::lines().len(), 1);

        fake::respond("GET api/translationRequest/5", 500, r#"{"message":"boom"}"#);
        let page = RequestDetail::new(Some(5));
        fake::block_on(page.load());
        assert_eq!(
            page.state.get_untracked(),
            DetailState::Error("boom".into())
        );

        let page = loaded();
        fake::respond("GET api/translationRequest/3", 500, "");
        fake::block_on(page.load());
        assert!(matches!(page.state.get_untracked(), DetailState::Loaded(_)));
    }

    // 01 G3 / T4: the reconnect reload replaces the shown detail (lines missed while
    // disconnected appear).
    #[test]
    fn t4_reload_replaces_detail() {
        let page = loaded();
        fake::respond(
            "GET api/translationRequest/3",
            200,
            &DETAIL.replace(r#""status":"InProgress""#, r#""status":"Completed""#),
        );
        fake::block_on(page.load());
        assert_eq!(detail(&page).status, TranslationStatus::Completed);
    }
}
