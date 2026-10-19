//! Recurring jobs (01 S7).
use crate::{
    api, components::settings::RequestGate, components::*, events::use_events, state::use_app,
};
use leptos::{prelude::*, task::spawn_local};
use lingarr_types::{
    enums::JobState,
    events::{Event, JobStateUpdated, Topic},
    schedule::RecurringJobStatus,
};

pub fn update_job(jobs: &mut [RecurringJobStatus], event: &JobStateUpdated) {
    for job in jobs {
        if job.id == event.job_id
            || job.job_method == event.job_id
            || job.current_job_id.as_deref() == Some(&event.job_id)
        {
            job.current_state = Some(event.state);
            job.is_currently_running = event.state == JobState::Processing;
        }
    }
}
#[component]
pub fn TasksPage() -> impl IntoView {
    let app = use_app();
    let events = use_events();
    let jobs = RwSignal::new(Vec::<RecurringJobStatus>::new());
    let pending_events = RwSignal::new(Vec::<JobStateUpdated>::new());
    let loading = RwSignal::new(false);
    let error = RwSignal::new(String::new());
    let starting = RwSignal::new(None::<String>);
    let load_gate = RequestGate::new();
    let start_gate = RequestGate::new();
    let reload = move || {
        let ticket = load_gate.begin();
        pending_events.set(Vec::new());
        loading.set(true);
        error.set(String::new());
        spawn_local(async move {
            let response = api::schedule::jobs().await;
            if !ticket.is_current() {
                return;
            }
            match response {
                Ok(mut v) => {
                    for event in pending_events.get_untracked() {
                        update_job(&mut v, &event);
                    }
                    jobs.set(v);
                }
                Err(e) => error.set(e.message().into()),
            }
            loading.set(false);
        });
    };
    reload();
    events.on_reconnect(reload);
    events.subscribe(&[Topic::JobProgress], move |event| {
        if let Event::JobStateUpdated(e) = event {
            // Merge events received during the pending snapshot after its response arrives.
            if loading.get_untracked() {
                pending_events.update(|v| v.push(e.clone()));
            }
            jobs.update(|v| update_job(v, e));
        }
    });
    view! { <Card title="Recurring tasks"><div class="grid gap-4">
        <Button on_click=move |_|reload()>"Reload"</Button>
        <StatusMessage message=error />
        <Show when=move || loading.get()><Loading /></Show>
        <Table><thead><tr><th>"Task"</th><th>"Current state"</th><th>"Last execution"</th><th>"Next execution (UTC)"</th><th>"Actions"</th></tr></thead><tbody>
            {move || jobs.get().into_iter().map(|job| {
                let id=job.id.clone();
                view! { <tr>
                    <td>{job.id}</td><td>{job.current_state.map(|s|format!("{s:?}")).unwrap_or_else(||"Planned".into())}</td>
                    <td>{job.last_execution.map(|t|t.to_rfc3339()).unwrap_or_else(||"Never".into())}</td>
                    <td>{job.next_execution.map(|t|t.to_rfc3339()).unwrap_or_else(||"Not scheduled".into())}</td>
                    <td><Button small=true disabled=Signal::derive(move || starting.get().is_some()) on_click=move |_| {
                        let ticket=start_gate.begin(); let id=id.clone(); starting.set(Some(id.clone())); error.set(String::new());
                        spawn_local(async move {
                            let response=api::schedule::start(&id).await;
                            if !ticket.is_current() {return;}
                            match response {Ok(())=>{app.notifications.success("Task queued"); reload();},Err(e)=>error.set(e.message().into())}
                            starting.set(None);
                        });
                    }>"Run"</Button></td>
                </tr> }
            }).collect_view()}
        </tbody></Table>
        <Show when=move || !loading.get() && error.get().is_empty() && jobs.with(Vec::is_empty)><p>"No recurring tasks"</p></Show>
    </div></Card> }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::transport::fake;
    // 01 S7 / 03 JobStateUpdated: load, run and apply state without opening another shared stream.
    #[test]
    fn tasks_flow() {
        fake::respond(
            "GET api/schedule/jobs",
            200,
            r#"[{"id":"SyncMovieJob","cron":"0 * * * *","queue":"indexing","jobMethod":"SyncMovieJob","isCurrentlyRunning":false}]"#,
        );
        fake::respond("POST api/schedule/job/start", 200, "");
        let mut jobs = fake::block_on(api::schedule::jobs()).unwrap();
        fake::block_on(api::schedule::start(&jobs[0].id)).unwrap();
        update_job(
            &mut jobs,
            &JobStateUpdated {
                job_id: "SyncMovieJob".into(),
                state: JobState::Processing,
            },
        );
        assert_eq!(jobs[0].current_state, Some(JobState::Processing));
        assert!(jobs[0].is_currently_running);
        assert_eq!(
            fake::lines(),
            ["GET api/schedule/jobs", "POST api/schedule/job/start"]
        );
        assert_eq!(
            fake::calls()[1].json(),
            serde_json::json!({"jobName":"SyncMovieJob"})
        );
    }
}
