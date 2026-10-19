//! Path mappings and directory browser (01 S6).
use crate::{
    api::{self, ApiResult},
    components::settings::RequestGate,
    components::*,
    state::use_app,
};
use leptos::{prelude::*, task::spawn_local};
use lingarr_types::{directory::DirectoryItem, enums::MediaType, mapping::PathMapping};

pub fn breadcrumbs(path: &str) -> Vec<(String, String)> {
    let mut result = vec![("/".into(), "/".into())];
    let mut full = String::new();
    for part in path.split('/').filter(|s| !s.is_empty()) {
        full.push('/');
        full.push_str(part);
        result.push((part.to_owned(), full.clone()));
    }
    result
}
pub fn parent_path(path: &str) -> String {
    let parts = breadcrumbs(path);
    parts
        .get(parts.len().saturating_sub(2))
        .map_or("/".into(), |(_, p)| p.clone())
}
pub async fn save_mappings(rows: &[PathMapping]) -> ApiResult<()> {
    api::mapping::set(rows).await
}

/// Loads and saves of the table share one generation, so a response that is stale by the
/// time it arrives (a GET begun before an edit or save) never overwrites newer data (01 S6).
#[derive(Debug, Default)]
pub struct MappingSync {
    generation: u64,
    loads: u32,
    dirty: bool,
    saving: bool,
    deferred: bool,
}
impl MappingSync {
    /// The table was edited: unsaved changes exist and any GET in flight is stale.
    pub fn edit(&mut self) {
        self.dirty = true;
        self.generation += 1;
    }
    /// Starts a load; returns its generation. A reconnect reload (`forced == false`) never
    /// discards unsaved edits and never runs during a save: it is deferred until the next
    /// successful save. A save in flight blocks every load.
    pub fn begin_load(&mut self, forced: bool) -> Option<u64> {
        if self.saving || (!forced && self.dirty) {
            self.deferred |= !forced;
            return None;
        }
        self.loads += 1;
        Some(self.generation)
    }
    /// A load responded; true when it is still current and its data may be applied.
    pub fn load_done(&mut self, generation: u64) -> bool {
        self.loads = self.loads.saturating_sub(1);
        if generation != self.generation || self.saving {
            return false;
        }
        self.dirty = false;
        self.deferred = false;
        true
    }
    pub fn loading(&self) -> bool {
        self.loads > 0
    }
    /// Starts a save of the current table; any GET in flight becomes stale.
    pub fn begin_save(&mut self) -> u64 {
        self.saving = true;
        self.generation += 1;
        self.generation
    }
    /// A save responded; true when the table should be reloaded now (a reconnect reload was
    /// deferred and nothing was edited since).
    pub fn save_done(&mut self, generation: u64, ok: bool) -> bool {
        self.saving = false;
        if ok && generation == self.generation {
            self.dirty = false;
        }
        let reload = ok && self.deferred && !self.dirty;
        if reload {
            self.deferred = false;
        }
        reload
    }
}

#[component]
pub fn MappingPage() -> impl IntoView {
    let app = use_app();
    let rows = RwSignal::new(Vec::<PathMapping>::new());
    let loading = RwSignal::new(false);
    let saving = RwSignal::new(false);
    let loaded = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let sync = RwSignal::new(MappingSync::default());
    let touch = move || sync.update(MappingSync::edit);
    let picker = RwSignal::new(false);
    let initial = RwSignal::new("/".to_owned());
    let target = RwSignal::new(None::<(usize, bool)>);
    let reload = move |forced: bool| {
        let Some(generation) = sync.try_update(|s| s.begin_load(forced)).flatten() else {
            return;
        };
        loading.set(true);
        error.set(String::new());
        spawn_local(async move {
            let response = api::mapping::get().await;
            // Disposed: nothing to update.
            let Some((current, still_loading)) = sync.try_update(|s| {
                let current = s.load_done(generation);
                (current, s.loading())
            }) else {
                return;
            };
            loading.set(still_loading);
            if !current {
                return;
            }
            match response {
                Ok(v) => {
                    rows.set(v);
                    loaded.set(true);
                }
                Err(e) => error.set(e.message().into()),
            }
        });
    };
    reload(true);
    crate::events::use_events().on_reconnect(move || reload(false));
    let browse = move |index: usize, source: bool| {
        target.set(Some((index, source)));
        let path = rows.with_untracked(|r| {
            if source {
                r[index].source_path.clone()
            } else {
                r[index].destination_path.clone()
            }
        });
        initial.set(if path.is_empty() { "/".into() } else { path });
        picker.set(true);
    };
    view! { <Card title="Path mappings" description="Map paths reported by Radarr and Sonarr to directories accessible to Lingarr. Save replaces all mappings.">
        <div class="grid gap-4">
            <StatusMessage message=error />
            <Show when=move || loading.get()><Loading /></Show>
            <Button disabled=saving on_click=move |_| reload(true)>"Reload"</Button>
            <Table><thead><tr><th>"Source path"</th><th>"Destination path"</th><th>"Media type"</th><th>"Actions"</th></tr></thead><tbody>
                <For each={move || (0..rows.with(Vec::len)).collect::<Vec<_>>()} key=|i| *i children=move |index| view! {
                    <tr>
                        <td><TextInput label="Source path" value=Signal::derive(move || rows.with(|r| r.get(index).map(|m|m.source_path.clone()).unwrap_or_default())) on_change=move |(v,_):(String,bool)| { touch(); rows.update(|r| if let Some(m)=r.get_mut(index) { m.source_path=v; }) } />
                            <Button small=true on_click=move |_| browse(index,true)>"Browse source"</Button></td>
                        <td><TextInput label="Destination path" value=Signal::derive(move || rows.with(|r| r.get(index).map(|m|m.destination_path.clone()).unwrap_or_default())) on_change=move |(v,_):(String,bool)| { touch(); rows.update(|r| if let Some(m)=r.get_mut(index) { m.destination_path=v; }) } />
                            <Button small=true on_click=move |_| browse(index,false)>"Browse destination"</Button></td>
                        <td><SelectInput label="Media type" options=Signal::derive(||vec![SelectOption::new("Movie","Movie"),SelectOption::new("Show","Show")])
                            value=Signal::derive(move || rows.with(|r| r.get(index).map(|m| format!("{:?}",m.media_type)).unwrap_or_default()))
                            on_change=move |v:String| { touch(); rows.update(|r| if let Some(m)=r.get_mut(index) {m.media_type=if v=="Show" {MediaType::Show} else {MediaType::Movie};}) } /></td>
                        <td><Button small=true on_click=move |_| { touch(); rows.update(|r| {r.remove(index);}) }>"Remove"</Button></td>
                    </tr>
                } />
            </tbody></Table>
            <Show when=move || loaded.get() && rows.with(Vec::is_empty)><p>"No mappings configured"</p></Show>
            <div class="flex gap-2">
                <Button disabled=Signal::derive(move || !loaded.get() || saving.get()) on_click=move |_| { touch(); rows.update(|r|r.push(PathMapping {source_path:String::new(),destination_path:String::new(),media_type:MediaType::Movie})) }>"Add mapping"</Button>
                <Button loading=saving disabled=Signal::derive(move || !loaded.get() || loading.get() || rows.with(|r|r.iter().any(|m|m.source_path.trim().is_empty() || m.destination_path.trim().is_empty()))) on_click=move |_| {
                    let generation=sync.try_update(MappingSync::begin_save).unwrap_or_default();
                    let data=rows.get_untracked(); saving.set(true); loading.set(false); error.set(String::new());
                    spawn_local(async move {
                        let response=save_mappings(&data).await;
                        // Disposed: nothing to update.
                        let Some(reload_now)=sync.try_update(|s| s.save_done(generation,response.is_ok())) else { return };
                        saving.set(false);
                        match response { Ok(())=>app.notifications.saved(),Err(e)=>error.set(e.message().into()) }
                        if reload_now { reload(false); }
                    });
                }>"Save mappings"</Button>
            </div>
        </div>
        <DirectoryPicker open=picker initial=initial on_select=move |path:String| {
            if let Some((index,source))=target.get_untracked() {touch(); rows.update(|r|if let Some(m)=r.get_mut(index) {if source {m.source_path=path;} else {m.destination_path=path;}});}
        } />
    </Card> }
}

#[component]
fn DirectoryPicker(
    open: RwSignal<bool>,
    initial: RwSignal<String>,
    #[prop(into)] on_select: Callback<String>,
) -> impl IntoView {
    let path = RwSignal::new("/".to_owned());
    let selected = RwSignal::new(None::<String>);
    let items = RwSignal::new(Vec::<DirectoryItem>::new());
    let loading = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let gate = RequestGate::new();
    let navigate = move |next: String| {
        let ticket = gate.begin();
        path.set(next.clone());
        selected.set(None);
        loading.set(true);
        error.set(String::new());
        items.set(Vec::new());
        spawn_local(async move {
            let response = api::directory::get(&next).await;
            if !ticket.is_current() {
                return;
            }
            match response {
                Ok(v) => items.set(v),
                Err(e) => error.set(e.message().into()),
            }
            loading.set(false);
        });
    };
    Effect::new(move |_| {
        if open.get() {
            navigate(initial.get_untracked());
        } else {
            let _ = gate.begin();
        }
    });
    view! { <Modal open=open title="Select directory">
        <div class="grid gap-3">
            <nav aria-label="Directory breadcrumbs" class="flex flex-wrap gap-2">
                {move || breadcrumbs(&path.get()).into_iter().map(|(label,target)| view! {<Button small=true on_click=move |_| navigate(target.clone())>{label}</Button>}).collect_view()}
            </nav>
            <p class="break-all">{move || path.get()}</p>
            <StatusMessage message=error />
            <Show when=move || loading.get()><Loading /></Show>
            <Button small=true on_click=move |_| navigate(parent_path(&path.get_untracked()))>"... (up)"</Button>
            <Button small=true on_click=move |_| navigate(path.get_untracked())>"Reload directory"</Button>
            <ul class="max-h-80 overflow-auto">
                <For each=move || items.get() key=|d| d.full_path.clone() children=move |d| {
                    let highlight=d.full_path.clone(); let enter=d.full_path.clone(); let select=d.full_path.clone();
                    view! { <li>
                        <button type="button" class="w-full rounded p-2 text-left hover:bg-accent/20" class:bg-accent=move || selected.get().as_ref()==Some(&highlight)
                            on:click=move |_|selected.set(Some(select.clone())) on:dblclick=move |_|navigate(enter.clone())>{d.name}</button>
                    </li> }
                } />
            </ul>
            <Show when=move || !loading.get() && error.get().is_empty() && items.with(Vec::is_empty)><p>"No subdirectories"</p></Show>
            <p>"Click to highlight; double-click to enter. Select confirms the highlighted or current directory."</p>
            <Button disabled=Signal::derive(move || loading.get() || !error.get().is_empty()) on_click=move |_| {on_select.run(selected.get_untracked().unwrap_or_else(||path.get_untracked())); open.set(false);}>"Select"</Button>
        </div>
    </Modal> }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::transport::fake;
    // 01 S6: load, navigate with encoded paths, edit, replace all and accept an empty mapping list.
    #[test]
    fn mappings_flow() {
        fake::respond(
            "GET api/mapping/get",
            200,
            r#"[{"sourcePath":"/media/movies","destinationPath":"/movies","mediaType":"Movie"}]"#,
        );
        fake::respond(
            "GET api/directory/get?path=%2Fmovies%2Fa%20b",
            200,
            r#"[{"name":"Child","fullPath":"/movies/a b/Child"}]"#,
        );
        fake::respond("POST api/mapping/set", 200, "");
        let mut rows = fake::block_on(api::mapping::get()).unwrap();
        let children = fake::block_on(api::directory::get("/movies/a b")).unwrap();
        rows[0].destination_path = children[0].full_path.clone();
        fake::block_on(save_mappings(&rows)).unwrap();
        assert_eq!(
            fake::calls()[2].json()[0]["destinationPath"],
            "/movies/a b/Child"
        );
        assert_eq!(
            fake::lines(),
            [
                "GET api/mapping/get",
                "GET api/directory/get?path=%2Fmovies%2Fa%20b",
                "POST api/mapping/set"
            ]
        );
        fake::respond("POST api/mapping/set", 200, "");
        fake::block_on(save_mappings(&[])).unwrap();
        assert_eq!(fake::calls()[3].json(), serde_json::json!([]));
    }
    // 01 S6 / G3: a reconnect reload never discards unsaved edits; it runs after the next save.
    #[test]
    fn reconnect_keeps_unsaved_edits() {
        let mut s = MappingSync::default();
        let load = s.begin_load(true).unwrap();
        assert!(s.load_done(load));
        s.edit();
        assert_eq!(s.begin_load(false), None, "dirty table: reload skipped");
        let save = s.begin_save();
        assert_eq!(s.begin_load(false), None, "save in flight: reload skipped");
        assert!(s.save_done(save, true), "reload once the save succeeded");
        assert!(s.begin_load(false).is_some());
        // A failed save keeps the edits and the deferred reload.
        let mut s = MappingSync::default();
        s.edit();
        assert_eq!(s.begin_load(false), None);
        let save = s.begin_save();
        assert!(!s.save_done(save, false));
        assert_eq!(s.begin_load(false), None);
        // Edited again during the save: the table is still dirty, no reload yet.
        let save = s.begin_save();
        s.edit();
        assert!(!s.save_done(save, true));
        assert_eq!(s.begin_load(false), None);
    }
    // 01 S6: load and save share a generation; a GET begun before an edit or save is dropped.
    #[test]
    fn stale_get_cannot_overwrite_newer_save() {
        let mut s = MappingSync::default();
        let stale = s.begin_load(false).unwrap();
        assert!(s.loading());
        let save = s.begin_save();
        assert!(!s.load_done(stale), "GET begun before the save");
        assert!(!s.loading());
        assert!(!s.save_done(save, true));
        // The same after an edit during a load.
        let load = s.begin_load(true).unwrap();
        s.edit();
        assert!(!s.load_done(load));
        // A response arriving during a save is never applied either.
        let mut s = MappingSync::default();
        let load = s.begin_load(true).unwrap();
        s.begin_save();
        assert!(!s.load_done(load));
    }
    // 01 S6: the calls: a deferred reconnect sends no GET until the save has completed.
    #[test]
    fn reconnect_during_save_sends_get_after_save() {
        fake::respond("POST api/mapping/set", 200, "");
        fake::respond("GET api/mapping/get", 200, "[]");
        let mut s = MappingSync::default();
        s.edit();
        let save = s.begin_save();
        assert!(s.begin_load(false).is_none());
        fake::block_on(save_mappings(&[])).unwrap();
        assert!(s.save_done(save, true));
        assert!(s.begin_load(false).is_some());
        fake::block_on(api::mapping::get()).unwrap();
        assert_eq!(
            fake::lines(),
            ["POST api/mapping/set", "GET api/mapping/get"]
        );
    }
    // 01 S6: root and parent navigation never escape the root breadcrumb.
    #[test]
    fn breadcrumb_navigation() {
        assert_eq!(parent_path("/"), "/");
        assert_eq!(parent_path("/movies/a/"), "/movies");
        assert_eq!(
            breadcrumbs("/movies/a b"),
            vec![
                ("/".into(), "/".into()),
                ("movies".into(), "/movies".into()),
                ("a b".into(), "/movies/a b".into())
            ]
        );
    }
}
