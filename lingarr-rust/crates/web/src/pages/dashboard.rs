//! Dashboard `/` (01 D1–D3): statistics, the daily chart, reset, and an About card.

use crate::api::{self, statistics::DEFAULT_DAYS};
use crate::components::{
    Button, ButtonVariant, Card, ConfirmDialog, EmptyState, ErrorState, Loading,
};
use crate::events::use_events;
use leptos::prelude::*;
use leptos::task::spawn_local;
use lingarr_types::statistics::{Counts, DailyStatistic, Statistics};

/// Window of the chart's moving average (days).
const AVERAGE_WINDOW: usize = 7;

/// The dashboard data (01 D1).
#[derive(Debug, Clone, Copy)]
struct Dashboard {
    statistics: RwSignal<Option<Statistics>>,
    daily: RwSignal<Vec<DailyStatistic>>,
    loading: RwSignal<bool>,
    resetting: RwSignal<bool>,
    error: RwSignal<String>,
    generation: RwSignal<u64>,
}

impl Dashboard {
    fn new() -> Self {
        Self {
            statistics: RwSignal::new(None),
            daily: RwSignal::new(Vec::new()),
            loading: RwSignal::new(true),
            resetting: RwSignal::new(false),
            error: RwSignal::new(String::new()),
            generation: RwSignal::new(0),
        }
    }

    /// 01 D1: `GET /api/statistics/daily/30`, then `GET /api/statistics`. A failed daily
    /// load only leaves the chart empty; a failed statistics load shows the error.
    async fn load(&self) {
        if self.loading.is_disposed() {
            return;
        }
        let generation = self.generation.get_untracked().wrapping_add(1);
        self.generation.set(generation);
        self.loading.set(true);
        let daily = api::statistics::daily(DEFAULT_DAYS).await;
        if self.generation.try_get_untracked() != Some(generation) {
            return;
        }
        if let Ok(daily) = daily {
            self.daily.set(daily);
        }
        let result = api::statistics::get().await;
        if self.generation.try_get_untracked() != Some(generation) {
            return;
        }
        match result {
            Ok(statistics) => {
                self.statistics.set(Some(statistics));
                self.error.set(String::new());
            }
            Err(e) => self.error.set(e.message().to_owned()),
        }
        self.loading.set(false);
    }

    /// 01 D2: `POST /api/statistics/reset`, then reload.
    async fn reset(&self) {
        if self.resetting.is_disposed() {
            return;
        }
        self.resetting.set(true);
        let result = api::statistics::reset().await;
        if self.resetting.is_disposed() {
            return;
        }
        match result {
            Ok(_) => self.load().await,
            Err(e) => self.error.set(e.message().to_owned()),
        }
        self.resetting.try_set(false);
    }
}

/// `translationsByMediaType[media_type]`, 0 when absent (01 D1: `Movie`, `Episode`).
fn translated(statistics: &Statistics, media_type: &str) -> i64 {
    statistics
        .translations_by_media_type
        .get(media_type)
        .copied()
        .unwrap_or(0)
}

/// Share of `total` that is translated, in percent (0–100).
fn percentage(translated: i64, total: i64) -> f64 {
    if total <= 0 {
        return 0.0;
    }
    (translated as f64 / total as f64 * 100.0).clamp(0.0, 100.0)
}

/// `1234567` → `"1,234,567"`.
fn format_number(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if n < 0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `openai` → `Openai` (the original capitalises the first letter).
fn service_name(service: &str) -> String {
    let mut chars = service.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// 01 D1 "Available Subtitles": `(LANGUAGE, count)`, codes uppercased.
fn subtitle_languages(counts: &Counts) -> Vec<(String, i64)> {
    counts
        .iter()
        .map(|(language, count)| (language.to_uppercase(), *count))
        .collect()
}

/// Trailing average over `window` values, rounded (the original's 7-day line).
fn moving_average(values: &[i64], window: usize) -> Vec<i64> {
    let window = window.max(1);
    (0..values.len())
        .map(|i| {
            let slice = &values[(i + 1).saturating_sub(window)..=i];
            (slice.iter().sum::<i64>() as f64 / slice.len() as f64).round() as i64
        })
        .collect()
}

/// Geometry of the daily chart in a `WIDTH` × `HEIGHT` view box.
#[derive(Debug, Clone, PartialEq)]
struct Chart {
    /// `(x, y, height, tooltip)` per day.
    bars: Vec<(f64, f64, f64, String)>,
    /// `points` of the average polyline.
    average: String,
    /// `(x, label)` of the dates shown under the axis (at most 10).
    labels: Vec<(f64, String)>,
    /// Top of the y axis.
    max: i64,
}

const WIDTH: f64 = 600.0;
const HEIGHT: f64 = 200.0;
const BAR_WIDTH: f64 = 8.0;

/// 01 D1: one bar of `translationCount` per date plus the moving average.
fn chart(daily: &[DailyStatistic]) -> Chart {
    let counts: Vec<i64> = daily
        .iter()
        .map(|d| i64::from(d.translation_count))
        .collect();
    let average = moving_average(&counts, AVERAGE_WINDOW);
    let max = counts
        .iter()
        .chain(&average)
        .copied()
        .max()
        .unwrap_or(0)
        .max(1);
    let step = WIDTH / daily.len().max(1) as f64;
    let x_of = |i: usize| step * i as f64 + step / 2.0;
    let y_of = |v: i64| HEIGHT - v as f64 / max as f64 * HEIGHT;
    let every = daily.len().div_ceil(10).max(1);
    Chart {
        bars: daily
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let y = y_of(i64::from(d.translation_count));
                let label = date_label(d);
                let tip = format!(
                    "{label}: {} translations (7-day average {})",
                    d.translation_count, average[i]
                );
                (x_of(i) - BAR_WIDTH / 2.0, y, HEIGHT - y, tip)
            })
            .collect(),
        average: average
            .iter()
            .enumerate()
            .map(|(i, v)| format!("{:.1},{:.1}", x_of(i), y_of(*v)))
            .collect::<Vec<_>>()
            .join(" "),
        labels: daily
            .iter()
            .enumerate()
            .step_by(every)
            .map(|(i, d)| (x_of(i), date_label(d)))
            .collect(),
        max,
    }
}

/// `Oct 19` (UTC).
fn date_label(day: &DailyStatistic) -> String {
    day.date.format("%b %-d").to_string()
}

#[component]
pub fn DashboardPage() -> impl IntoView {
    let data = Dashboard::new();
    let load = move || spawn_local(async move { data.load().await });
    load();
    // 01 G3: reload what the page shows on every (re)connect.
    use_events().on_reconnect(load);

    view! {
        <div class="grid grid-cols-1 gap-4 p-4 md:p-6 lg:grid-cols-2">
            <div class="lg:col-span-2">
                <MediaOverview data=data retry=Callback::new(move |()| load()) />
            </div>
            <TranslationActivity data=data />
            <LanguageStatistics data=data />
            <div class="lg:col-span-2">
                <About />
            </div>
        </div>
    }
}

/// 01 D1: "Movies" and "TV Shows" totals against translated counts.
#[component]
fn MediaOverview(data: Dashboard, retry: Callback<()>) -> impl IntoView {
    let body = move || {
        let error = data.error.get();
        if data.loading.get() && data.statistics.with(Option::is_none) {
            return view! { <Loading /> }.into_any();
        }
        if !error.is_empty() {
            return view! { <ErrorState message=error on_retry=retry /> }.into_any();
        }
        match data.statistics.get() {
            None => view! { <EmptyState message="No statistics available" /> }.into_any(),
            Some(s) => view! {
                <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
                    <StatCard title="Movies" total=i64::from(s.total_movies) translated=translated(&s, "Movie") />
                    <StatCard title="TV Shows" total=i64::from(s.total_episodes) translated=translated(&s, "Episode") />
                </div>
            }
            .into_any(),
        }
    };
    view! { <Card title="Media Overview">{body}</Card> }
}

#[component]
fn StatCard(title: &'static str, total: i64, translated: i64) -> impl IntoView {
    let width = format!("width: {:.1}%", percentage(translated, total));
    view! {
        <div class="rounded-lg bg-primary p-4 shadow-sm">
            <div class="flex justify-between">
                <div>
                    <h3 class="text-sm font-medium opacity-70">{title}</h3>
                    <p class="mt-2 text-2xl font-bold">{format_number(total)}</p>
                </div>
                <div class="text-right">
                    <h3 class="text-sm font-medium opacity-70">"Translated"</h3>
                    <p class="mt-2 text-xl font-bold text-accent-content">{format_number(translated)}</p>
                </div>
            </div>
            <div class="mt-2 h-2 w-full overflow-hidden rounded-full bg-secondary">
                <div class="h-full rounded-full bg-accent transition-all duration-500" style=width></div>
            </div>
        </div>
    }
}

#[component]
fn Metric(title: &'static str, value: i64) -> impl IntoView {
    view! {
        <div class="rounded-lg bg-primary p-4 shadow-sm">
            <h3 class="text-sm font-medium opacity-70">{title}</h3>
            <p class="mt-2 text-2xl font-bold">{format_number(value)}</p>
        </div>
    }
}

/// A small `label / count` tile.
#[component]
fn CountTile(label: String, count: i64) -> impl IntoView {
    view! {
        <div class="rounded-sm bg-primary p-2">
            <h4 class="text-xs font-medium opacity-70">{label}</h4>
            <p class="text-lg font-bold">{format_number(count)}</p>
        </div>
    }
}

/// 01 D1: lines, files and characters translated, and the per-service counts.
#[component]
fn TranslationActivity(data: Dashboard) -> impl IntoView {
    let value = move |f: fn(&Statistics) -> i64| data.statistics.with(|s| s.as_ref().map_or(0, f));
    view! {
        <Card title="Translation Activity">
            {move || view! {
                <div class="grid grid-cols-1 gap-4 md:grid-cols-2 lg:grid-cols-1 xl:grid-cols-2">
                    <Metric title="Lines Translated" value=value(|s| s.total_lines_translated) />
                    <Metric title="Files Processed" value=value(|s| s.total_files_translated) />
                    <div class="xl:col-span-2">
                        <Metric title="Characters Translated" value=value(|s| s.total_characters_translated) />
                    </div>
                </div>
            }}
            {move || {
                let services = data.statistics.with(|s| {
                    s.as_ref().map(|s| s.translations_by_service.clone()).unwrap_or_default()
                });
                (!services.is_empty()).then(|| view! {
                    <div class="mt-4">
                        <h3 class="mb-4 text-sm font-medium">"Translation Services"</h3>
                        <div class="grid grid-cols-2 gap-2 xl:grid-cols-3">
                            {services
                                .into_iter()
                                .map(|(service, count)| view! { <CountTile label=service_name(&service) count=count /> })
                                .collect_view()}
                        </div>
                    </div>
                })
            }}
        </Card>
    }
}

/// 01 D1, D2: the daily chart, "Available Subtitles" per language, and the reset button.
#[component]
fn LanguageStatistics(data: Dashboard) -> impl IntoView {
    let confirm_open = RwSignal::new(false);
    let chart_view = move || {
        let daily = data.daily.get();
        if daily.is_empty() {
            return if data.loading.get() {
                view! { <Loading /> }.into_any()
            } else {
                view! { <EmptyState message="No statistics available." /> }.into_any()
            };
        }
        view! { <DailyChart chart=chart(&daily) /> }.into_any()
    };
    let languages = move || {
        let languages = data.statistics.with(|s| {
            s.as_ref()
                .map(|s| subtitle_languages(&s.subtitles_by_language))
                .unwrap_or_default()
        });
        (!languages.is_empty()).then(|| view! {
            <div class="mt-4">
                <h3 class="mb-2 text-sm font-medium">"Available Subtitles"</h3>
                <div class="grid grid-cols-3 gap-2 md:grid-cols-4 xl:grid-cols-6">
                    {languages
                        .into_iter()
                        .map(|(language, count)| view! { <CountTile label=language count=count /> })
                        .collect_view()}
                </div>
            </div>
        })
    };
    view! {
        <Card title="Language Statistics">
            {chart_view}
            {languages}
            <div class="mt-4 flex justify-end">
                <Button
                    variant=ButtonVariant::Ghost
                    small=true
                    loading=data.resetting
                    disabled=data.loading
                    on_click=move |_| confirm_open.set(true)
                >
                    "Reset statistics"
                </Button>
            </div>
            <ConfirmDialog
                open=confirm_open
                title="Reset statistics"
                message="Are you sure you want to reset all statistics? This action cannot be undone."
                confirm_label="Reset"
                danger=true
                on_confirm=move |_| spawn_local(async move { data.reset().await })
            />
        </Card>
    }
}

/// The daily translations as SVG bars with the 7-day average line.
#[component]
fn DailyChart(chart: Chart) -> impl IntoView {
    let bars = chart
        .bars
        .into_iter()
        .map(|(x, y, height, tip)| {
            view! {
                <rect x=x y=y width=BAR_WIDTH height=height rx="2" class="fill-accent opacity-60">
                    <title>{tip}</title>
                </rect>
            }
        })
        .collect_view();
    let labels = chart
        .labels
        .into_iter()
        .map(|(x, label)| view! {
            <text x=x y=HEIGHT + 16.0 text-anchor="middle" class="fill-current text-[10px] opacity-70">{label}</text>
        })
        .collect_view();
    view! {
        <div class="w-full">
            <div class="mb-2 flex gap-4 text-xs opacity-80">
                <span class="inline-flex items-center gap-1">
                    <span class="inline-block h-2 w-2 rounded-full bg-accent"></span>
                    "Daily Translations"
                </span>
                <span class="inline-flex items-center gap-1">
                    <span class="inline-block h-0.5 w-3 bg-accent-content"></span>
                    "7-Day Average"
                </span>
                <span class="ml-auto">{format!("max {}", chart.max)}</span>
            </div>
            <svg
                viewBox=format!("0 0 {WIDTH} {}", HEIGHT + 24.0)
                class="h-64 w-full"
                preserveAspectRatio="none"
                role="img"
                aria-label="Daily translations"
            >
                <line x1="0" y1=HEIGHT x2=WIDTH y2=HEIGHT class="stroke-accent" stroke-width="1"></line>
                {bars}
                <polyline
                    points=chart.average
                    fill="none"
                    class="stroke-accent-content"
                    stroke-width="2"
                    stroke-linejoin="round"
                ></polyline>
                {labels}
            </svg>
        </div>
    }
}

/// 01 D3: the original's ChangeLog/Roadmap become one static card (09 decision 13).
#[component]
fn About() -> impl IntoView {
    view! {
        <Card title="About Lingarr">
            <div class="flex flex-col gap-2 text-sm opacity-80">
                <p>
                    "Lingarr translates the subtitles of your Radarr and Sonarr libraries with the AI service you configure. "
                    "Pick target languages under Settings → Services, choose what to include on the Movies and TV Shows pages, "
                    "and follow every request on the Translations page."
                </p>
                <p>
                    "Translations run on demand (click a subtitle badge) or on a schedule (Settings → Automation). "
                    "The counters above cover every translation since the last reset."
                </p>
            </div>
        </Card>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::media::test_support::{hold, poll};
    use crate::api::transport::fake;
    use chrono::{TimeZone, Utc};
    use std::pin::pin;

    const STATISTICS: &str = r#"{
        "id": 1, "totalLinesTranslated": 1234567, "totalFilesTranslated": 8,
        "totalCharactersTranslated": 503, "totalMovies": 3, "totalEpisodes": 4, "totalSubtitles": 16,
        "translationsByMediaType": {"Movie": 5, "Episode": 3},
        "translationsByService": {"localai": 8},
        "subtitlesByLanguage": {"en": 7, "nl": 4},
        "languagePairs": {"en:nl": 2},
        "createdAt": "2026-10-01T00:00:00Z", "updatedAt": "2026-10-19T00:00:00Z"
    }"#;
    const DAILY: &str = r#"[
        {"id": 1, "date": "2026-10-18T00:00:00Z", "translationCount": 2},
        {"id": 2, "date": "2026-10-19T00:00:00Z", "translationCount": 6}
    ]"#;

    fn day(day: u32, count: i32) -> DailyStatistic {
        DailyStatistic {
            id: day as i32,
            date: Utc.with_ymd_and_hms(2026, 10, day, 0, 0, 0).unwrap(),
            translation_count: count,
        }
    }

    // 01 D1: daily stats (30 days), then the statistics; cards read the media-type counts.
    #[test]
    fn d1_load_statistics() {
        fake::respond("GET api/statistics/daily/30", 200, DAILY);
        fake::respond("GET api/statistics", 200, STATISTICS);
        let data = Dashboard::new();
        fake::block_on(data.load());
        assert_eq!(
            fake::lines(),
            ["GET api/statistics/daily/30", "GET api/statistics"]
        );
        let s = data.statistics.get_untracked().unwrap();
        assert_eq!(translated(&s, "Movie"), 5);
        assert_eq!(translated(&s, "Episode"), 3);
        assert_eq!(translated(&s, "Show"), 0);
        assert_eq!(data.daily.get_untracked().len(), 2);
        assert!(!data.loading.get_untracked());
        assert_eq!(data.error.get_untracked(), "");
        assert_eq!(
            subtitle_languages(&s.subtitles_by_language),
            [("EN".to_owned(), 7), ("NL".to_owned(), 4)]
        );
        assert_eq!(service_name("localai"), "Localai");
        assert_eq!(service_name(""), "");
        assert_eq!(format_number(s.total_lines_translated), "1,234,567");
        assert_eq!(format_number(0), "0");
        assert_eq!(format_number(-1000), "-1,000");
        assert_eq!(format_number(100), "100");
    }

    // 01 D1: a failed statistics load shows the message; a failed daily load only empties
    // the chart.
    #[test]
    fn d1_load_errors() {
        fake::respond("GET api/statistics/daily/30", 500, "");
        fake::respond(
            "GET api/statistics",
            500,
            r#"{"message":"database is locked"}"#,
        );
        let data = Dashboard::new();
        fake::block_on(data.load());
        assert_eq!(data.error.get_untracked(), "database is locked");
        assert!(data.daily.get_untracked().is_empty());
        assert!(data.statistics.get_untracked().is_none());
        assert!(!data.loading.get_untracked());
    }

    // 01 D2: reset, then reload both.
    #[test]
    fn d2_reset_then_reload() {
        fake::respond(
            "POST api/statistics/reset",
            200,
            r#"{"message":"Statistics have been reset successfully"}"#,
        );
        fake::respond("GET api/statistics/daily/30", 200, "[]");
        fake::respond("GET api/statistics", 200, STATISTICS);
        let data = Dashboard::new();
        data.daily.set(vec![day(1, 3)]);
        fake::block_on(data.reset());
        assert_eq!(
            fake::lines(),
            [
                "POST api/statistics/reset",
                "GET api/statistics/daily/30",
                "GET api/statistics"
            ]
        );
        assert!(data.daily.get_untracked().is_empty());
        assert!(data.statistics.get_untracked().is_some());
        assert!(!data.resetting.get_untracked());

        // A failed reset shows the message and reloads nothing.
        fake::respond("POST api/statistics/reset", 500, r#"{"message":"nope"}"#);
        fake::block_on(data.reset());
        assert_eq!(data.error.get_untracked(), "nope");
        assert_eq!(fake::lines().len(), 4);
    }

    // 01 D1/D2/G3: navigation during every load/reset await must not touch disposed data.
    #[test]
    fn dashboard_requests_survive_disposal() {
        for endpoint in ["daily", "statistics", "reset"] {
            let owner = Owner::new();
            let data = owner.with(Dashboard::new);
            if endpoint == "reset" {
                fake::respond("POST api/statistics/reset", 200, r#"{"message":"reset"}"#);
            } else {
                fake::respond("GET api/statistics/daily/30", 200, DAILY);
                if endpoint == "statistics" {
                    fake::respond("GET api/statistics", 200, STATISTICS);
                }
            }
            let release = hold(endpoint);
            let mut request = pin!(async {
                if endpoint == "reset" {
                    data.reset().await
                } else {
                    data.load().await
                }
            });
            assert!(poll(request.as_mut()).is_pending());
            let count = fake::calls().len();
            owner.cleanup();
            assert!(data.loading.is_disposed());
            release.set(true);
            assert!(poll(request.as_mut()).is_ready());
            assert_eq!(fake::calls().len(), count);
        }
    }

    // 01 D1: the translated share fills the bar, capped at 100 %.
    #[test]
    fn stat_percentages() {
        assert_eq!(percentage(1, 4), 25.0);
        assert_eq!(percentage(5, 3), 100.0);
        assert_eq!(percentage(3, 0), 0.0);
    }

    // 01 D1: chart of `translationCount` per date with the 7-day average.
    #[test]
    fn daily_chart() {
        assert_eq!(moving_average(&[2, 4, 6], 2), [2, 3, 5]);
        assert_eq!(moving_average(&[], 7), Vec::<i64>::new());
        let c = chart(&[day(18, 2), day(19, 6)]);
        assert_eq!(c.max, 6);
        assert_eq!(c.bars.len(), 2);
        // Day 2 is the tallest bar: full height.
        assert_eq!(c.bars[1].2, HEIGHT);
        assert!((c.bars[0].2 - HEIGHT / 3.0).abs() < 1e-9);
        assert!(c.bars[1].3.starts_with("Oct 19: 6 translations"));
        assert_eq!(
            c.labels.iter().map(|l| l.1.as_str()).collect::<Vec<_>>(),
            ["Oct 18", "Oct 19"]
        );
        assert_eq!(c.average.split(' ').count(), 2);
        // 30 days show at most 10 date labels; an all-zero chart still has a scale.
        let month: Vec<_> = (1..=30).map(|d| day(d, 0)).collect();
        let c = chart(&month);
        assert!(c.labels.len() <= 10);
        assert_eq!(c.max, 1);
        assert!(c.bars.iter().all(|b| b.2 == 0.0));
    }
}
