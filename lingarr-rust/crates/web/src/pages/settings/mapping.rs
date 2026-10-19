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

#[component]
pub fn MappingPage() -> impl IntoView {
    let app = use_app();
    let rows = RwSignal::new(Vec::<PathMapping>::new());
    let loading = RwSignal::new(false);
    let saving = RwSignal::new(false);
    let loaded = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let load_gate = RequestGate::new();
    let save_gate = RequestGate::new();
    let picker = RwSignal::new(false);
    let initial = RwSignal::new("/".to_owned());
    let target = RwSignal::new(None::<(usize, bool)>);
    let reload = move || {
        let ticket = load_gate.begin();
        loading.set(true);
        error.set(String::new());
        spawn_local(async move {
            let response = api::mapping::get().await;
            if !ticket.is_current() {
                return;
            }
            match response {
                Ok(v) => {
                    rows.set(v);
                    loaded.set(true);
                }
                Err(e) => error.set(e.message().into()),
            }
            loading.set(false);
        });
    };
    reload();
    crate::events::use_events().on_reconnect(reload);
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
            <Button on_click=move |_| reload()>"Reload"</Button>
            <Table><thead><tr><th>"Source path"</th><th>"Destination path"</th><th>"Media type"</th><th>"Actions"</th></tr></thead><tbody>
                <For each={move || (0..rows.with(Vec::len)).collect::<Vec<_>>()} key=|i| *i children=move |index| view! {
                    <tr>
                        <td><TextInput label="Source path" value=Signal::derive(move || rows.with(|r| r.get(index).map(|m|m.source_path.clone()).unwrap_or_default())) on_change=move |(v,_):(String,bool)| rows.update(|r| if let Some(m)=r.get_mut(index) { m.source_path=v; }) />
                            <Button small=true on_click=move |_| browse(index,true)>"Browse source"</Button></td>
                        <td><TextInput label="Destination path" value=Signal::derive(move || rows.with(|r| r.get(index).map(|m|m.destination_path.clone()).unwrap_or_default())) on_change=move |(v,_):(String,bool)| rows.update(|r| if let Some(m)=r.get_mut(index) { m.destination_path=v; }) />
                            <Button small=true on_click=move |_| browse(index,false)>"Browse destination"</Button></td>
                        <td><SelectInput label="Media type" options=Signal::derive(||vec![SelectOption::new("Movie","Movie"),SelectOption::new("Show","Show")])
                            value=Signal::derive(move || rows.with(|r| r.get(index).map(|m| format!("{:?}",m.media_type)).unwrap_or_default()))
                            on_change=move |v:String| rows.update(|r| if let Some(m)=r.get_mut(index) {m.media_type=if v=="Show" {MediaType::Show} else {MediaType::Movie};}) /></td>
                        <td><Button small=true on_click=move |_| rows.update(|r| {r.remove(index);})>"Remove"</Button></td>
                    </tr>
                } />
            </tbody></Table>
            <Show when=move || loaded.get() && rows.with(Vec::is_empty)><p>"No mappings configured"</p></Show>
            <div class="flex gap-2">
                <Button disabled=Signal::derive(move || !loaded.get() || saving.get()) on_click=move |_| rows.update(|r|r.push(PathMapping {source_path:String::new(),destination_path:String::new(),media_type:MediaType::Movie}))>"Add mapping"</Button>
                <Button loading=saving disabled=Signal::derive(move || !loaded.get() || loading.get() || rows.with(|r|r.iter().any(|m|m.source_path.trim().is_empty() || m.destination_path.trim().is_empty()))) on_click=move |_| {
                    let ticket=save_gate.begin(); let data=rows.get_untracked(); saving.set(true); error.set(String::new());
                    spawn_local(async move {
                        let response=save_mappings(&data).await;
                        if !ticket.is_current() { return; }
                        match response { Ok(())=>app.notifications.saved(),Err(e)=>error.set(e.message().into()) }
                        saving.set(false);
                    });
                }>"Save mappings"</Button>
            </div>
        </div>
        <DirectoryPicker open=picker initial=initial on_select=move |path:String| {
            if let Some((index,source))=target.get_untracked() {rows.update(|r|if let Some(m)=r.get_mut(index) {if source {m.source_path=path;} else {m.destination_path=path;}});}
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
