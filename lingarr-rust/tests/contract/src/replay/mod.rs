//! C2: replay the recorded contract against the real Rust process (10 Wave C).
mod app;
mod events;
mod policy;
mod reconcile;
mod session;
mod sse;

use crate::{
    fixture::Fixture,
    media::MediaTree,
    mocks,
    normalize::{Diff, Mismatch, Normalizer, shape_eq},
};
use anyhow::{Context, Result};
use app::App;
use policy::Policy;
use serde_json::json;
use session::Session;

#[derive(Default)]
struct Summary {
    passed: usize,
    allowed: usize,
    pending: usize,
    failed: usize,
}

/// Print a report line and keep the full text in `target/contract-replay.log`
/// (captured test output is truncated by long runs).
fn say(line: String) {
    use std::io::Write;
    println!("{line}");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(app::workspace().join("target/contract-replay.log"))
    {
        let _ = writeln!(file, "{line}");
    }
}

/// Build, boot, replay in filename order, and reap the server even on error.
pub async fn run() -> Result<()> {
    let _ = std::fs::remove_file(app::workspace().join("target/contract-replay.log"));
    let media = MediaTree::build()?;
    let radarr = mocks::start_radarr().await?;
    let sonarr = mocks::start_sonarr().await?;
    let openai = mocks::start_openai().await?;
    let policy = Policy::load()?;
    let mut app = App::start().await?;
    let normalizer = Normalizer::new()
        .with(media.root().to_string_lossy(), "<media>")
        .with(radarr.base_url(), "<radarr>")
        .with(sonarr.base_url(), "<sonarr>")
        .with(openai.base_url(), "<openai>")
        .with(app.base.clone(), "<server>");
    let result = async {
        let mut session = Session::new(app.base.clone(), normalizer)?;
        replay(&mut session, &policy).await
    };
    let result = tokio::select! { result = result => result, _ = tokio::signal::ctrl_c() => Err(anyhow::anyhow!("contract replay interrupted")) };
    app.stop().await;
    if result.is_err() {
        eprintln!("Rust server log:\n{}", app.logs());
    }
    result
}

async fn replay(session: &mut Session, policy: &Policy) -> Result<()> {
    let directory = app::workspace().join("tests/contract/fixtures");
    let mut files = std::fs::read_dir(directory)?
        .map(|e| e.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    files.retain(|p| p.extension().is_some_and(|e| e == "json"));
    files.sort();
    let mut total_failed = 0;
    for path in files {
        let file = path.file_name().unwrap().to_string_lossy();
        let fixture: Fixture =
            serde_json::from_slice(&std::fs::read(&path)?).with_context(|| file.to_string())?;
        let mut summary = Summary::default();
        for (index, step) in fixture.steps.iter().enumerate() {
            let pending = policy.pending(&file, index, step);
            let route_pending = policy
                .pending
                .routes
                .iter()
                .any(|r| policy::prefix_matches(&step.request.path, &r.prefix));
            let response = if route_pending {
                None
            } else {
                Some(session.send(step).await)
            };
            let waits = if pending.is_some() {
                &[][..]
            } else {
                &step.wait_for
            };
            let (actual_events, errors) = session.collect(waits).await;
            let mut mismatches: Vec<Mismatch> = errors
                .into_iter()
                .map(|error| Mismatch {
                    path: "/events/connection-or-wait".into(),
                    reason: error,
                    expected: json!("healthy stream and satisfied waits"),
                    actual: json!("failure"),
                })
                .collect();
            let label = format!(
                "{file} step {index} {} {}",
                step.request.method, step.request.path
            );
            let mut allowed = Vec::new();
            if let Some(reason) = pending {
                // Send supported requests whose waits depend on W2 so later fixtures
                // still receive their setup. The whole dependent step is PENDING;
                // stream-health errors remain infrastructure failures.
                if mismatches.is_empty() {
                    summary.pending += 1;
                    say(format!("PENDING {label}: {reason}"));
                }
            } else {
                if let Some(response) = &response {
                    match response {
                        Ok(actual) => compare_response(
                            policy,
                            &file,
                            index,
                            &fixture,
                            actual,
                            &mut mismatches,
                            &mut allowed,
                        )?,
                        Err(error) => mismatches.push(session::transport_mismatch(error)),
                    }
                }
                let expected_events: Vec<_> = fixture
                    .events
                    .iter()
                    .filter(|e| e.after_step == index)
                    .filter(|_| {
                        !(policy.applies("completed-cancel", &file, index, step)
                            && index == 28
                            && response
                                .as_ref()
                                .and_then(|r| r.as_ref().ok())
                                .is_some_and(|r| r.status == 400))
                    })
                    .cloned()
                    .collect();
                let (event_diff, event_allowed) = events::compare_reconciled(
                    &expected_events,
                    &actual_events,
                    step,
                    response
                        .as_ref()
                        .and_then(|r| r.as_ref().ok())
                        .map(|r| r.status),
                    policy.applies("automation-final", &file, index, step),
                    policy.applies("remove-event", &file, index, step),
                    policy.event_reconciliation(&file, index, step),
                );
                mismatches.extend(event_diff);
                if event_allowed {
                    allowed.push("09 decision 2 / 03 (or scoped Q27/Q40 event allowance)".into());
                }
                if mismatches.is_empty() {
                    if allowed.is_empty() {
                        summary.passed += 1;
                        say(format!("PASS {label}"));
                    } else {
                        summary.allowed += 1;
                        say(format!("ALLOWED {label}: {}", allowed.join(", ")));
                    }
                }
            }
            if !mismatches.is_empty() {
                summary.failed += 1;
                say(format!(
                    "FAILED {label}{}\n{}",
                    step.note
                        .as_ref()
                        .map(|n| format!(" ({n})"))
                        .unwrap_or_default(),
                    Diff { mismatches }
                ));
            }
        }
        say(format!(
            "SUMMARY {file}: passed={} allowed={} pending={} failed={}",
            summary.passed, summary.allowed, summary.pending, summary.failed
        ));
        total_failed += summary.failed;
    }
    session::ensure_no_failures(total_failed)
}
fn compare_response(
    policy: &Policy,
    file: &str,
    index: usize,
    fixture: &Fixture,
    actual: &crate::fixture::Response,
    mismatches: &mut Vec<Mismatch>,
    allowed: &mut Vec<String>,
) -> Result<()> {
    let actual = &policy.actual(file, index, &fixture.steps[index], actual);
    let actual_value = response_value(actual);
    let recorded = response_value(&fixture.steps[index].response);
    // Run narrow identity reconciliation before any raw-match shortcut. In
    // particular, image mappings must be learned even when ids happen to match.
    let images_match = policy.image_identity_matches(file, index, fixture, actual);
    let (expected, used) = if images_match && shape_eq(&recorded, &actual_value).is_ok() {
        (fixture.steps[index].response.clone(), vec![])
    } else {
        policy.expected(file, index, fixture, actual)
    };
    if expected.headers.keys().eq(actual.headers.keys()) && expected.headers != actual.headers {
        mismatches.push(Mismatch {
            path: "/headers".into(),
            reason: "cookie markers differ".into(),
            expected: json!(expected.headers),
            actual: json!(actual.headers),
        });
    }
    if let Err(diff) = shape_eq(&response_value(&expected), &actual_value) {
        mismatches.extend(diff.mismatches);
    }
    allowed.extend(used);
    Ok(())
}

// Include optional envelope fields on both sides so Mismatch points to the field
// itself rather than repeating the entire response for a missing header/type.
fn response_value(response: &crate::fixture::Response) -> serde_json::Value {
    json!({"status":response.status,"contentType":response.content_type,"headers":response.headers,"stream":response.stream,"body":response.body})
}
