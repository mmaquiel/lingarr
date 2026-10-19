//! Translations `/translations` (01 T1–T3).

use super::common::{
    LanguageBadge, ProgressBar, StatusBadge, action_label, allowed_actions, format_date_time,
    is_final,
};
use crate::api::translations::{self, Action, RequestsQuery};
use crate::base::href;
use crate::components::{
    Button, ButtonVariant, EmptyState, ErrorState, Icon, IconKind, Loading, Pagination,
    SelectInput, SelectOption, SortState, Table, TextInput,
};
use crate::events::use_events;
use crate::state::use_notifications;
use leptos::prelude::*;
use leptos::task::spawn_local;
use lingarr_types::enums::{MediaType, TranslationStatus};
use lingarr_types::events::{Event, RequestProgress, Topic};
use lingarr_types::paging::PagedResult;
use lingarr_types::requests::TranslationRequest;

/// One list row: the request and its live progress (only `RequestProgress` carries it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestRow {
    pub request: TranslationRequest,
    pub progress: i32,
}

/// The loaded page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListPage {
    pub items: Vec<RequestRow>,
    pub total_count: i64,
    pub page_size: i32,
}

impl From<PagedResult<TranslationRequest>> for ListPage {
    fn from(page: PagedResult<TranslationRequest>) -> Self {
        Self {
            items: page
                .items
                .into_iter()
                .map(|request| RequestRow {
                    request,
                    progress: 0,
                })
                .collect(),
            total_count: page.total_count,
            page_size: page.page_size,
        }
    }
}

/// 01 T1 / 03: applies a `RequestProgress` to the row with its id. A row in a final state
/// ignores a non-final status (a late event). Error text and stack trace keep their old
/// value when the event has none. Returns whether a row changed.
pub fn apply_progress(rows: &mut [RequestRow], p: &RequestProgress) -> bool {
    let Some(row) = rows.iter_mut().find(|r| r.request.id == p.id) else {
        return false;
    };
    if is_final(row.request.status) && !is_final(p.status) {
        return false;
    }
    let request = &mut row.request;
    request.status = p.status;
    request.completed_at = p.completed_at;
    if p.error_message.is_some() {
        request.error_message.clone_from(&p.error_message);
    }
    if p.stack_trace.is_some() {
        request.stack_trace.clone_from(&p.stack_trace);
    }
    row.progress = p.progress;
    true
}

/// 01 T1: the progress bar's value, only while InProgress.
pub fn list_progress(row: &RequestRow) -> Option<i32> {
    (row.request.status == TranslationStatus::InProgress).then_some(row.progress)
}

/// Sort choices of 01 T1.
const SORT_OPTIONS: [(&str, &str); 3] = [
    ("CreatedAt", "Sort by Added"),
    ("CompletedAt", "Sort by Completed"),
    ("Title", "Sort by Title"),
];

/// The list page's state and flows (01 T1–T3).
#[derive(Debug, Clone, Copy)]
pub struct RequestList {
    pub search: RwSignal<String>,
    pub sort: RwSignal<SortState>,
    pub page_number: RwSignal<i32>,
    pub page: RwSignal<ListPage>,
    pub loaded: RwSignal<bool>,
    pub error: RwSignal<String>,
    pub selected: RwSignal<Vec<TranslationRequest>>,
    /// Rows with an action in flight.
    pub busy: RwSignal<Vec<i32>>,
    /// Bumped by every load; an older response is dropped.
    seq: StoredValue<u64>,
    /// Events awaiting reconciliation with the latest snapshot.
    pending: StoredValue<Option<Vec<RequestProgress>>>,
}

impl RequestList {
    pub fn new() -> Self {
        let q = RequestsQuery::default();
        Self {
            search: RwSignal::new(q.search_query),
            sort: RwSignal::new(SortState::new(q.order_by, q.ascending)),
            page_number: RwSignal::new(q.page_number),
            page: RwSignal::new(ListPage::default()),
            loaded: RwSignal::new(false),
            error: RwSignal::new(String::new()),
            selected: RwSignal::new(Vec::new()),
            busy: RwSignal::new(Vec::new()),
            seq: StoredValue::new(0),
            pending: StoredValue::new(None),
        }
    }

    /// The current query. Tracked, so an effect over it reloads on every change.
    pub fn query(&self) -> RequestsQuery {
        let sort = self.sort.get();
        RequestsQuery {
            page_number: self.page_number.get(),
            search_query: self.search.get(),
            order_by: sort.order_by,
            ascending: sort.ascending,
        }
    }

    /// 01 T1: `GET /api/translationRequest/requests` for the current query.
    pub async fn reload(self) {
        if self.is_disposed() {
            return;
        }
        let query = self.query_untracked();
        let seq = self.seq.with_value(|s| s + 1);
        self.seq.set_value(seq);
        self.pending.update_value(|events| {
            events.get_or_insert_default();
        });
        let result = translations::requests(&query).await;
        // spawn_local outlives its component. Check without reading disposed state.
        if self.seq.try_get_value() != Some(seq) {
            return;
        }
        let pending = self.pending.write_value().take().unwrap_or_default();
        match result {
            Ok(page) => {
                let mut page = ListPage::from(page);
                self.page.with_untracked(|previous| {
                    for row in &mut page.items {
                        if let Some(old) = previous.items.iter().find(|old| {
                            old.request.id == row.request.id
                                && is_final(old.request.status)
                                && !is_final(row.request.status)
                        }) {
                            *row = old.clone();
                        }
                    }
                });
                for event in pending {
                    apply_progress(&mut page.items, &event);
                }
                self.page.set(page);
                self.error.set(String::new());
            }
            Err(e) => self.error.set(e.message().to_owned()),
        }
        self.loaded.set(true);
    }

    fn is_disposed(&self) -> bool {
        self.seq.try_get_value().is_none()
    }

    fn query_untracked(&self) -> RequestsQuery {
        untrack(|| self.query())
    }

    /// The page's event subscriber: live `RequestProgress` (01 T1).
    pub fn apply_event(&self, event: &Event) {
        if self.is_disposed() {
            return;
        }
        if let Event::RequestProgress(p) = event {
            self.pending.update_value(|events| {
                if let Some(events) = events {
                    events.push(p.clone());
                }
            });
            self.page.update(|page| {
                apply_progress(&mut page.items, p);
            });
        }
    }

    /// Search by title; a non-empty search goes back to page 1 (as 01 M1).
    pub fn set_search(&self, value: String) {
        if !value.is_empty() {
            self.page_number.set(1);
        }
        self.search.set(value);
    }

    /// 01 T2: runs one action with the row's whole request object, then reloads the page
    /// (statuses change server-side; Retry adds a new row, Remove drops one).
    pub async fn act(self, action: Action, request: TranslationRequest) -> Result<(), String> {
        if self.is_disposed() {
            return Ok(());
        }
        let id = request.id;
        self.busy.update(|b| b.push(id));
        let result = translations::perform(action, &request).await;
        if self.is_disposed() {
            return Ok(());
        }
        self.reload().await;
        if self.is_disposed() {
            return Ok(());
        }
        self.busy.update(|b| b.retain(|i| *i != id));
        result.map(|_| ()).map_err(|e| e.message().to_owned())
    }

    /// 01 T3: `remove` for every selected row (Pending/InProgress ones included, 09 Q27),
    /// one after the other, then clears the selection and reloads. Returns the errors.
    pub async fn delete_selected(self) -> Vec<String> {
        if self.is_disposed() {
            return Vec::new();
        }
        let selected = self.selected.get_untracked();
        let mut errors = Vec::new();
        for request in &selected {
            let result = translations::perform(Action::Remove, request).await;
            if self.is_disposed() {
                return Vec::new();
            }
            if let Err(e) = result {
                errors.push(format!("{}: {}", request.title, e.message()));
            }
        }
        self.clear_selection();
        self.reload().await;
        if self.is_disposed() {
            return Vec::new();
        }
        errors
    }

    pub fn is_selected(&self, id: i32) -> bool {
        self.selected.with(|s| s.iter().any(|r| r.id == id))
    }

    pub fn toggle_select(&self, request: &TranslationRequest) {
        self.selected.update(|s| {
            if let Some(i) = s.iter().position(|r| r.id == request.id) {
                s.remove(i);
            } else {
                s.push(request.clone());
            }
        });
    }

    /// Every row of the page is selected. Tracked.
    pub fn all_selected(&self) -> bool {
        self.page
            .with(|p| !p.items.is_empty() && p.items.iter().all(|r| self.is_selected(r.request.id)))
    }

    /// Selects every row of the page, or clears the selection when all are selected.
    pub fn toggle_select_all(&self) {
        if untrack(|| self.all_selected()) {
            self.clear_selection();
        } else {
            let all = self
                .page
                .with_untracked(|p| p.items.iter().map(|r| r.request.clone()).collect());
            self.selected.set(all);
        }
    }

    pub fn clear_selection(&self) {
        self.selected.set(Vec::new());
    }
}

#[component]
pub fn TranslationsPage() -> impl IntoView {
    let list = RequestList::new();
    let events = use_events();
    let notifications = use_notifications();
    let select_mode = RwSignal::new(false);
    let deleting = RwSignal::new(false);

    // Initial load and a reload on every query change (search, sort, page).
    Effect::new(move |_| {
        list.query();
        spawn_local(list.reload());
    });
    events.subscribe(&[Topic::TranslationRequests], move |e| list.apply_event(e));
    // 01 G3 / 03 §Reconnect: no replay, so reload on every open.
    events.on_reconnect(move || spawn_local(list.reload()));

    let toggle_select_mode = move |_| {
        select_mode.update(|m| *m = !*m);
        if !select_mode.get_untracked() {
            list.clear_selection();
        }
    };
    let delete_selected = move |_| {
        deleting.set(true);
        spawn_local(async move {
            let errors = list.delete_selected().await;
            if list.is_disposed() {
                return;
            }
            if !errors.is_empty() {
                notifications.error(errors.join("; "));
            }
            deleting.set(false);
        });
    };

    let sort_options = Signal::derive(|| {
        SORT_OPTIONS
            .iter()
            .map(|(v, l)| SelectOption::new(*v, *l))
            .collect::<Vec<_>>()
    });

    view! {
        <div class="flex w-full flex-col gap-4 p-4">
            <div class="flex flex-wrap items-end justify-between gap-3 rounded-lg bg-secondary p-4">
                <div class="w-full md:w-72">
                    <TextInput
                        id="translations-search"
                        placeholder="Search by title..."
                        value=list.search
                        debounce_ms=300
                        on_change=move |(v, _): (String, bool)| list.set_search(v)
                    />
                </div>
                <div class="flex flex-wrap items-center gap-2">
                    {move || select_mode.get().then(|| view! {
                        <Button
                            variant=ButtonVariant::Danger
                            small=true
                            loading=deleting
                            disabled=Signal::derive(move || list.selected.with(Vec::is_empty))
                            on_click=delete_selected
                        >
                            {move || format!("Delete ({})", list.selected.with(Vec::len))}
                        </Button>
                    })}
                    <Button variant=ButtonVariant::Primary small=true on_click=toggle_select_mode>
                        {move || if select_mode.get() { "Cancel" } else { "Select" }}
                    </Button>
                    <div class="w-48">
                        <SelectInput
                            id="translations-sort"
                            options=sort_options
                            value=Signal::derive(move || list.sort.with(|s| s.order_by.clone()))
                            on_change=move |field: String| {
                                list.sort.update(|s| s.order_by = field);
                            }
                        />
                    </div>
                    <Button
                        variant=ButtonVariant::Primary
                        small=true
                        title="Sort direction"
                        on_click=move |_| list.sort.update(|s| s.ascending = !s.ascending)
                    >
                        {move || {
                            let (kind, label) = if list.sort.with(|s| s.ascending) {
                                (IconKind::ChevronUp, "Asc")
                            } else {
                                (IconKind::ChevronDown, "Desc")
                            };
                            view! { <Icon kind=kind class="h-3 w-3" /> {label} }
                        }}
                    </Button>
                    <Button
                        variant=ButtonVariant::Ghost
                        small=true
                        title="Reload"
                        on_click=move |_| spawn_local(list.reload())
                    >
                        <Icon kind=IconKind::Reload />
                    </Button>
                </div>
            </div>

            {move || {
                if !list.loaded.get() {
                    return view! { <Loading /> }.into_any();
                }
                let error = list.error.get();
                if !error.is_empty() && list.page.with(|p| p.items.is_empty()) {
                    return view! {
                        <ErrorState message=error on_retry=Callback::new(move |()| spawn_local(list.reload())) />
                    }
                    .into_any();
                }
                if list.page.with(|p| p.items.is_empty()) {
                    return view! { <EmptyState message="No translation requests found" /> }.into_any();
                }
                view! { <RequestTable list=list select_mode=select_mode /> }.into_any()
            }}

            {move || (list.page.with(|p| p.total_count) > 0).then(|| view! {
                <Pagination
                    page=list.page_number
                    total_count=Signal::derive(move || list.page.with(|p| p.total_count))
                    page_size=Signal::derive(move || list.page.with(|p| p.page_size))
                />
            })}
        </div>
    }
}

#[component]
fn RequestTable(list: RequestList, select_mode: RwSignal<bool>) -> impl IntoView {
    let notifications = use_notifications();
    let run = move |action: Action, request: TranslationRequest| {
        spawn_local(async move {
            let result = list.act(action, request).await;
            if list.is_disposed() {
                return;
            }
            if let Err(message) = result {
                notifications.error(message);
            }
        });
    };

    let rows = move || {
        list.page
            .get()
            .items
            .into_iter()
            .map(|row| {
                let request = row.request.clone();
                let id = request.id;
                let progress = list_progress(&row);
                let busy = move || list.busy.with(|b| b.contains(&id));
                let actions = allowed_actions(request.status)
                    .iter()
                    .map(|&action| {
                        let (label, title) = action_label(action);
                        let target = request.clone();
                        let variant = if action == Action::Remove {
                            ButtonVariant::Danger
                        } else {
                            ButtonVariant::Primary
                        };
                        view! {
                            <Button
                                small=true
                                variant=variant
                                title=title
                                disabled=Signal::derive(busy)
                                on_click=move |_| run(action, target.clone())
                            >
                                {label}
                            </Button>
                        }
                    })
                    .collect_view();
                let select_target = request.clone();
                let title_hint = (request.media_type == MediaType::Episode).then(|| request.title.clone());
                view! {
                    <tr class="hover:bg-accent/5">
                        <td class="max-w-xs truncate" title=title_hint>{request.title.clone()}</td>
                        <td><LanguageBadge code=request.source_language.clone() /></td>
                        <td><LanguageBadge code=request.target_language.clone() /></td>
                        <td><StatusBadge status=request.status /></td>
                        <td class="w-40">
                            {progress.map(|p| view! {
                                <div class="flex items-center gap-2">
                                    <ProgressBar progress=p />
                                    <span class="text-xs">{format!("{p}%")}</span>
                                </div>
                            })}
                        </td>
                        <td class="whitespace-nowrap text-xs">
                            {request.completed_at.map(format_date_time)}
                        </td>
                        <td>
                            <div class="flex items-center justify-end gap-1">
                                <a
                                    href=href(&format!("/translations/{id}"))
                                    class="inline-flex items-center rounded-md border border-accent px-2 py-1 text-xs hover:brightness-125"
                                    title="View details"
                                >
                                    <Icon kind=IconKind::Eye />
                                </a>
                                {move || busy().then(|| view! { <Icon kind=IconKind::Spinner /> })}
                                {actions}
                            </div>
                        </td>
                        {move || select_mode.get().then(|| {
                            let target = select_target.clone();
                            view! {
                                <td class="text-center">
                                    <input
                                        type="checkbox"
                                        class="h-4 w-4 accent-accent"
                                        prop:checked=move || list.is_selected(id)
                                        on:change=move |_| list.toggle_select(&target)
                                    />
                                </td>
                            }
                        })}
                    </tr>
                }
            })
            .collect_view()
    };

    view! {
        <Table>
            <thead>
                <tr>
                    <th>"Title"</th>
                    <th>"Source"</th>
                    <th>"Target"</th>
                    <th>"Status"</th>
                    <th>"Progress"</th>
                    <th>"Completed"</th>
                    <th class="text-right">"Actions"</th>
                    {move || select_mode.get().then(|| view! {
                        <th class="text-center">
                            <input
                                type="checkbox"
                                class="h-4 w-4 accent-accent"
                                title="Select all"
                                prop:checked=move || list.all_selected()
                                on:change=move |_| list.toggle_select_all()
                            />
                        </th>
                    })}
                </tr>
            </thead>
            <tbody>{rows}</tbody>
        </Table>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::translations::test_support::{assert_pending, hold_response};
    use crate::api::transport::fake;
    use crate::events::decode;
    use serde_json::json;
    use std::pin::pin;

    /// A page of four rows from the contract fixture (05-translation), timestamps filled in.
    const PAGE: &str = r#"{"items":[
        {"completedAt":"2024-01-01T10:00:00Z","createdAt":"2024-01-01T09:00:00Z","errorMessage":"Translation was cancelled","id":4,"jobId":"j4","mediaId":2,"mediaType":"Movie","sourceLanguage":"en","status":"Cancelled","subtitleToTranslate":"/movies/The Matrix (1999)/The.Matrix.1999.en.srt","targetLanguage":"nl","title":"The Matrix","updatedAt":"2024-01-01T10:00:00Z"},
        {"createdAt":"2024-01-01T08:00:00Z","id":3,"jobId":"j3","mediaId":1,"mediaType":"Movie","sourceLanguage":"en","status":"InProgress","subtitleToTranslate":"/movies/Inception (2010)/Inception.2010.en.srt","targetLanguage":"nl","title":"Inception","updatedAt":"2024-01-01T08:00:00Z"},
        {"createdAt":"2024-01-01T07:00:00Z","id":2,"mediaId":2,"mediaType":"Movie","sourceLanguage":"en","status":"Pending","targetLanguage":"nl","title":"Content request","updatedAt":"2024-01-01T07:00:00Z"},
        {"completedAt":"2024-01-01T06:30:00Z","createdAt":"2024-01-01T06:00:00Z","id":1,"mediaId":2,"mediaType":"Movie","sourceLanguage":"en","status":"Completed","targetLanguage":"nl","title":"Content request","updatedAt":"2024-01-01T06:30:00Z"}
    ],"pageNumber":1,"pageSize":20,"totalCount":4}"#;

    const DEFAULT_PATH: &str =
        "GET api/translationRequest/requests?pageNumber=1&orderBy=CreatedAt&ascending=false";

    fn loaded() -> RequestList {
        fake::set_location("/translations");
        fake::respond(DEFAULT_PATH, 200, PAGE);
        let list = RequestList::new();
        fake::block_on(list.reload());
        list
    }

    fn status_of(list: &RequestList, id: i32) -> TranslationStatus {
        list.page.with_untracked(|p| {
            p.items
                .iter()
                .find(|r| r.request.id == id)
                .unwrap()
                .request
                .status
        })
    }

    fn progress(json: &str) -> Event {
        decode("RequestProgress", json).unwrap()
    }

    // 01 T1: default query is CreatedAt newest first (09 Q5 fixed); search, sort and page
    // go into the query; a non-empty search resets to page 1.
    #[test]
    fn t1_list_query() {
        let list = loaded();
        assert_eq!(fake::lines(), [DEFAULT_PATH]);
        assert_eq!(list.page.with_untracked(|p| p.items.len()), 4);
        assert_eq!(list.page.with_untracked(|p| p.total_count), 4);

        list.page_number.set(3);
        list.sort.set(list.sort.get_untracked().toggled("Title"));
        list.set_search("the matrix".into());
        fake::respond(
            "GET api/translationRequest/requests?pageNumber=1&searchQuery=the%20matrix&orderBy=Title&ascending=true",
            200,
            r#"{"items":[],"pageNumber":1,"pageSize":20,"totalCount":0}"#,
        );
        fake::block_on(list.reload());
        assert_eq!(
            fake::lines()[1],
            "GET api/translationRequest/requests?pageNumber=1&searchQuery=the%20matrix&orderBy=Title&ascending=true"
        );
        assert!(list.page.with_untracked(|p| p.items.is_empty()));

        // An empty search keeps the page.
        list.page_number.set(2);
        list.set_search(String::new());
        assert_eq!(list.page_number.get_untracked(), 2);
    }

    // 01 T1: live `RequestProgress` updates the row; a final status is never overwritten by
    // a non-final one from a late event; other ids are ignored.
    #[test]
    fn t1_live_progress() {
        let list = loaded();
        list.apply_event(&progress(
            r#"{"id":3,"jobId":"j3","progress":67,"status":"InProgress"}"#,
        ));
        let row = list.page.with_untracked(|p| p.items[1].clone());
        assert_eq!(row.progress, 67);
        assert_eq!(list_progress(&row), Some(67));

        list.apply_event(&progress(
            r#"{"id":3,"completedAt":"2024-01-01T08:05:00Z","progress":100,"status":"Completed"}"#,
        ));
        assert_eq!(status_of(&list, 3), TranslationStatus::Completed);
        let row = list.page.with_untracked(|p| p.items[1].clone());
        assert!(row.request.completed_at.is_some());
        assert_eq!(list_progress(&row), None);

        // Late non-final event after the final one: ignored.
        list.apply_event(&progress(r#"{"id":3,"progress":67,"status":"InProgress"}"#));
        assert_eq!(status_of(&list, 3), TranslationStatus::Completed);

        // Final → another final status is applied; the error text is kept when absent.
        list.apply_event(&progress(r#"{"id":4,"progress":0,"status":"Failed"}"#));
        let row = list.page.with_untracked(|p| p.items[0].clone());
        assert_eq!(row.request.status, TranslationStatus::Failed);
        assert_eq!(
            row.request.error_message.as_deref(),
            Some("Translation was cancelled")
        );

        // Unknown id and other events: nothing changes.
        let before = list.page.get_untracked();
        list.apply_event(&progress(r#"{"id":99,"progress":5,"status":"InProgress"}"#));
        list.apply_event(&decode("ActiveTranslations", "[]").unwrap());
        assert_eq!(list.page.get_untracked(), before);
    }

    // 01 T1: a failed load shows the server message; an older response doesn't win.
    #[test]
    fn t1_load_error() {
        fake::set_location("/translations");
        fake::respond(DEFAULT_PATH, 500, r#"{"message":"boom"}"#);
        let list = RequestList::new();
        fake::block_on(list.reload());
        assert!(list.loaded.get_untracked());
        assert_eq!(list.error.get_untracked(), "boom");
    }

    // 01 T2: Cancel posts the whole request object, then the page reloads.
    #[test]
    fn t2_cancel_posts_request_then_reloads() {
        let list = loaded();
        let request = list.page.with_untracked(|p| p.items[1].request.clone());
        assert_eq!(allowed_actions(request.status), [Action::Cancel]);
        fake::respond(
            "POST api/translationRequest/cancel",
            200,
            "Translation request with id 3 has been cancelled",
        );
        fake::respond(
            DEFAULT_PATH,
            200,
            &PAGE.replace(r#""status":"InProgress""#, r#""status":"Cancelled""#),
        );
        fake::block_on(list.act(Action::Cancel, request)).unwrap();
        assert_eq!(
            fake::lines(),
            [
                DEFAULT_PATH,
                "POST api/translationRequest/cancel",
                DEFAULT_PATH
            ]
        );
        let body = fake::calls()[1].json();
        assert_eq!(body["id"], json!(3));
        assert_eq!(body["title"], json!("Inception"));
        assert_eq!(body["status"], json!("InProgress"));
        assert_eq!(body["mediaType"], json!("Movie"));
        assert_eq!(status_of(&list, 3), TranslationStatus::Cancelled);
        assert!(list.busy.get_untracked().is_empty());
    }

    // 01 T2: Resume / Retry / Remove go to their endpoints; an error (e.g. resume of a
    // Completed request → 404) is returned and the page still reloads.
    #[test]
    fn t2_other_actions() {
        let list = loaded();
        let cancelled = list.page.with_untracked(|p| p.items[0].request.clone());
        let completed = list.page.with_untracked(|p| p.items[3].request.clone());
        assert!(allowed_actions(cancelled.status).contains(&Action::Resume));
        assert!(!allowed_actions(completed.status).contains(&Action::Resume));

        for (action, path) in [
            (Action::Resume, "POST api/translationRequest/resume"),
            (Action::Retry, "POST api/translationRequest/retry"),
            (Action::Remove, "POST api/translationRequest/remove"),
        ] {
            fake::respond(path, 200, "ok");
            fake::respond(DEFAULT_PATH, 200, PAGE);
            fake::block_on(list.act(action, cancelled.clone())).unwrap();
            let lines = fake::lines();
            assert_eq!(lines[lines.len() - 2], path);
            assert_eq!(lines[lines.len() - 1], DEFAULT_PATH);
            assert_eq!(fake::calls()[lines.len() - 2].json()["id"], json!(4));
        }

        fake::respond("POST api/translationRequest/resume", 404, "");
        fake::respond(DEFAULT_PATH, 200, PAGE);
        let n = fake::lines().len();
        assert!(fake::block_on(list.act(Action::Resume, completed)).is_err());
        assert_eq!(fake::lines().len(), n + 2);
    }

    // 01 T3 / 09 Q27: any row can be selected (Pending/InProgress too); "Delete (N)" removes
    // them one by one, clears the selection and reloads; failures are reported.
    #[test]
    fn t3_bulk_delete_includes_active_rows() {
        let list = loaded();
        let rows: Vec<_> = list
            .page
            .with_untracked(|p| p.items.iter().map(|r| r.request.clone()).collect());
        list.toggle_select(&rows[1]); // InProgress
        list.toggle_select(&rows[2]); // Pending
        list.toggle_select(&rows[3]); // Completed
        list.toggle_select(&rows[3]); // toggled off again
        assert!(list.is_selected(3) && list.is_selected(2) && !list.is_selected(1));
        assert!(!list.all_selected());

        fake::respond("POST api/translationRequest/remove", 200, "removed");
        fake::respond("POST api/translationRequest/remove", 404, "");
        fake::respond(DEFAULT_PATH, 200, PAGE);
        let errors = fake::block_on(list.delete_selected());
        assert_eq!(
            fake::lines()[1..],
            [
                "POST api/translationRequest/remove",
                "POST api/translationRequest/remove",
                DEFAULT_PATH
            ]
        );
        let calls = fake::calls();
        assert_eq!(calls[1].json()["id"], json!(3));
        assert_eq!(calls[2].json()["id"], json!(2));
        assert_eq!(errors.len(), 1);
        assert!(errors[0].starts_with("Content request: "));
        assert!(list.selected.get_untracked().is_empty());
    }

    // 01 T3: select all selects every row of the page; again clears.
    #[test]
    fn t3_select_all() {
        let list = loaded();
        list.toggle_select_all();
        assert!(list.all_selected());
        assert_eq!(list.selected.with_untracked(Vec::len), 4);
        list.toggle_select_all();
        assert!(list.selected.get_untracked().is_empty());
    }

    // 01 T1 / 09 decision 13: slow GET continuations are harmless after navigation,
    // including failures and futures that were spawned but not polled before cleanup.
    #[test]
    fn t1_disposal_during_load() {
        for status in [200, 500] {
            let owner = Owner::new();
            let list = owner.with(RequestList::new);
            fake::respond(DEFAULT_PATH, status, PAGE);
            let ready = hold_response();
            let mut load = pin!(list.reload());
            assert_pending(load.as_mut());
            owner.cleanup();
            assert!(list.page.is_disposed());
            ready.set(true);
            fake::block_on(load);
            let count = fake::lines().len();
            fake::block_on(list.reload());
            assert_eq!(fake::lines().len(), count);
        }
    }

    // 01 T2/T3 / 09 decision 13: disposal during either the POST or its reload must
    // stop all later page access (and any remaining bulk-delete POSTs).
    #[test]
    fn t2_t3_disposal_during_actions() {
        for bulk in [false, true] {
            for during_reload in [false, true] {
                let owner = Owner::new();
                let list = owner.with(loaded);
                let request = list.page.with_untracked(|p| p.items[1].request.clone());
                let path = if bulk {
                    list.toggle_select_all();
                    "POST api/translationRequest/remove"
                } else {
                    "POST api/translationRequest/cancel"
                };
                // A gate for each POST lets the reload case pass the POSTs immediately.
                let post_count = if bulk && during_reload { 4 } else { 1 };
                for _ in 0..post_count {
                    fake::respond(path, 200, "ok");
                    if during_reload {
                        hold_response().set(true);
                    }
                }
                if during_reload {
                    fake::respond(DEFAULT_PATH, 200, PAGE);
                }
                let ready = hold_response();
                let before = fake::lines().len();
                let mut action = pin!(async move {
                    if bulk {
                        assert!(list.delete_selected().await.is_empty());
                    } else {
                        list.act(Action::Cancel, request).await.unwrap();
                    }
                });
                assert_pending(action.as_mut());
                let expected = if during_reload { post_count + 1 } else { 1 };
                assert_eq!(fake::lines().len(), before + expected);
                owner.cleanup();
                assert!(list.busy.is_disposed());
                ready.set(true);
                fake::block_on(action);
                assert_eq!(fake::lines().len(), before + expected);
            }
        }
    }

    // 01 T1 / 03 reconnect: events during initial/reconnect GETs survive stale snapshots;
    // a late non-final event and a later stale GET cannot undo completion.
    #[test]
    fn t1_events_during_load() {
        for initial in [true, false] {
            let list = if initial {
                RequestList::new()
            } else {
                loaded()
            };
            fake::respond(DEFAULT_PATH, 200, PAGE);
            let ready = hold_response();
            let mut load = pin!(list.reload());
            assert_pending(load.as_mut());
            list.apply_event(&progress(r#"{"id":3,"progress":100,"status":"Completed","completedAt":"2024-01-01T08:05:00Z"}"#));
            list.apply_event(&progress(r#"{"id":3,"progress":10,"status":"InProgress"}"#));
            ready.set(true);
            fake::block_on(load);
            assert_eq!(status_of(&list, 3), TranslationStatus::Completed);
            let row = list.page.with_untracked(|p| p.items[1].clone());
            assert_eq!(row.progress, 100);
            assert!(row.request.completed_at.is_some());
            fake::respond(DEFAULT_PATH, 200, PAGE);
            fake::block_on(list.reload());
            assert_eq!(status_of(&list, 3), TranslationStatus::Completed);
        }
    }

    // 01 T1: only the latest GET wins; events from an overlapping load are retained.
    #[test]
    fn t1_overlapping_loads() {
        let list = RequestList::new();
        fake::respond(DEFAULT_PATH, 200, PAGE);
        let ready = hold_response();
        let mut older = pin!(list.reload());
        assert_pending(older.as_mut());
        list.apply_event(&progress(r#"{"id":3,"progress":100,"status":"Completed"}"#));
        fake::respond(DEFAULT_PATH, 200, PAGE);
        fake::block_on(list.reload());
        assert_eq!(status_of(&list, 3), TranslationStatus::Completed);
        let before = list.page.get_untracked();
        ready.set(true);
        fake::block_on(older);
        assert_eq!(list.page.get_untracked(), before);
    }
}
