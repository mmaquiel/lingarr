use lingarr_types::{
    auth::*, directory::*, enums::*, error::*, events::*, logs::*, mapping::*, media::*, paging::*,
    requests::*, schedule::*, settings::*, statistics::*, templates::*, translate::*, version::*,
    webhook::*,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::fmt::Debug;

fn without_nulls(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.retain(|_, value| !value.is_null());
            fields.values_mut().for_each(without_nulls);
        }
        Value::Array(items) => items.iter_mut().for_each(without_nulls),
        _ => {}
    }
}

fn round_trip<T: DeserializeOwned + Serialize + PartialEq + Debug>(mut example: Value) {
    let data: T = serde_json::from_value(example.clone()).unwrap();
    let serialized = serde_json::to_value(&data).unwrap();
    without_nulls(&mut example);
    assert_eq!(serialized, example);
    assert_eq!(serde_json::from_value::<T>(serialized).unwrap(), data);
}

// 02 §Auth POST /login.
#[test]
fn auth_login() {
    round_trip::<LoginRequest>(
        serde_json::from_str(r#"{"username":"admin","password":"secret"}"#).unwrap(),
    );
}

// 02 §Auth POST /signup.
#[test]
fn auth_signup() {
    round_trip::<SignupRequest>(
        serde_json::from_str(r#"{"username":"newuser","password":"secret"}"#).unwrap(),
    );
}

// 02 §Auth POST /onboarding.
#[test]
fn auth_onboarding() {
    round_trip::<OnboardingRequest>(serde_json::from_str(r#"{"enableUserAuth":"false"}"#).unwrap());
}

// 02 §Auth GET /authenticated.
#[test]
fn auth_authenticated() {
    round_trip::<AuthenticatedResponse>(
        serde_json::from_str(
            r#"{"authenticated":true,"authType":"Cookie","requiresOnboarding":false}"#,
        )
        .unwrap(),
    );
}

// 02 §Auth GET /authenticated, missing authType.
#[test]
fn auth_unauthenticated() {
    round_trip::<AuthenticatedResponse>(
        serde_json::from_str(
            r#"{"authenticated":false,"authType":null,"requiresOnboarding":true}"#,
        )
        .unwrap(),
    );
}

// 02 §Auth POST /apikey/generate.
#[test]
fn auth_api_key() {
    round_trip::<ApiKeyResponse>(
        serde_json::from_str(r#"{"apiKey":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}"#)
            .unwrap(),
    );
}

// 02 §Auth GET /users.
#[test]
fn auth_user() {
    round_trip::<UserResponse>(
        serde_json::from_str(
            r#"{"id":1,"username":"admin","createdAt":"2026-10-18T10:20:30Z","lastLoginAt":null}"#,
        )
        .unwrap(),
    );
}

// 02 §Auth PUT /users/{id}.
#[test]
fn auth_update_user() {
    round_trip::<UpdateUserRequest>(
        serde_json::from_str(r#"{"username":null,"password":"new-secret"}"#).unwrap(),
    );
}

// 02 §Auth GET /users/any.
#[test]
fn auth_any_users() {
    round_trip::<AnyUsersResponse>(serde_json::from_str(r#"true"#).unwrap());
}

// 02 §Settings POST /.
#[test]
fn settings_body() {
    round_trip::<SettingRequest>(
        serde_json::from_str(r#"{"key":"auth_enabled","value":"false"}"#).unwrap(),
    );
}

// 02 §Settings POST /multiple/get.
#[test]
fn settings_get_keys() {
    round_trip::<MultipleGetRequest>(
        serde_json::from_str(r#"["auth_enabled","service_type"]"#).unwrap(),
    );
}

// 02 §Settings POST /multiple/get.
#[test]
fn settings_get_map() {
    round_trip::<MultipleGetResponse>(
        serde_json::from_str(r#"{"auth_enabled":"false","service_type":"[\"openai\"]"}"#).unwrap(),
    );
}

// 02 §Settings POST /multiple/set.
#[test]
fn settings_set_map() {
    round_trip::<MultipleSetRequest>(
        serde_json::from_str(r#"{"source_language":"en","target_languages":"[\"sv\"]"}"#).unwrap(),
    );
}

// 02 §Settings POST /multiple/encrypted/get.
#[test]
fn settings_decrypted_map() {
    round_trip::<MultipleEncryptedGetResponse>(
        serde_json::from_str(r#"{"openai_api_key":"secret"}"#).unwrap(),
    );
}

// 02 §Media GET /movies images; 07 §Tables images.
#[test]
fn media_image() {
    round_trip::<ImageResponse>(
        serde_json::from_str(
            r#"{"id":4,"type":"poster","path":"/MediaCover/poster.jpg","showId":null,"movieId":7}"#,
        )
        .unwrap(),
    );
}

// 02 §Media Subtitle.
#[test]
fn media_subtitle() {
    round_trip::<Subtitle>(serde_json::from_str(r#"{"path":"/movies/Example/en.srt","fileName":"en.srt","language":"en","caption":"English","format":".srt","isEmbedded":false}"#).unwrap());
}

// 02 §Media GET /movies.
#[test]
fn media_movie() {
    round_trip::<MovieResponse>(serde_json::from_str(r#"{"id":7,"radarrId":70,"title":"Example","fileName":"Example.mkv","path":"/movies/Example","dateAdded":"2026-10-18T10:20:30Z","images":[{"id":4,"type":"poster","path":"/MediaCover/poster.jpg","showId":null,"movieId":7}],"subtitles":[{"path":"/movies/Example/en.srt","fileName":"en.srt","language":"en","caption":"English","format":".srt","isEmbedded":false}],"includeInTranslation":true,"translationAgeThreshold":24}"#).unwrap());
}

// 02 §Media GET /movies; 07 §Tables movies nullable columns.
#[test]
fn media_movie_nulls() {
    round_trip::<MovieResponse>(serde_json::from_str(r#"{"id":7,"radarrId":70,"title":"Example","fileName":null,"path":"/movies/Example","dateAdded":null,"images":[{"id":4,"type":"poster","path":"/MediaCover/poster.jpg","showId":null,"movieId":7}],"subtitles":[{"path":"/movies/Example/en.srt","fileName":"en.srt","language":"en","caption":"English","format":".srt","isEmbedded":false}],"includeInTranslation":true,"translationAgeThreshold":null}"#).unwrap());
}

// 02 §Media GET /shows, cycles excluded; 07 §Tables shows/seasons/episodes.
#[test]
fn media_show_graph() {
    round_trip::<ShowResponse>(serde_json::from_str(r#"{"id":6,"sonarrId":60,"title":"Example Show","path":"/shows/Example","dateAdded":null,"images":[],"seasons":[{"id":8,"seasonNumber":1,"path":null,"includeInTranslation":false,"episodes":[{"id":9,"sonarrId":90,"episodeNumber":1,"title":"Pilot","fileName":null,"path":null,"includeInTranslation":false,"dateAdded":null,"mediaHash":null,"seasonId":null,"createdAt":null,"updatedAt":null}],"showId":null,"createdAt":null,"updatedAt":null}],"includeInTranslation":false,"translationAgeThreshold":null,"createdAt":null,"updatedAt":null}"#).unwrap());
}

// 02 §Media POST /include.
#[test]
fn media_include() {
    round_trip::<IncludeRequest>(
        serde_json::from_str(r#"{"mediaType":"Season","id":8,"include":true}"#).unwrap(),
    );
}

// 02 §Media POST /include/all.
#[test]
fn media_include_all() {
    round_trip::<IncludeAllRequest>(
        serde_json::from_str(r#"{"mediaType":"Show","include":false}"#).unwrap(),
    );
}

// 02 §Media GET /include/summary.
#[test]
fn media_include_summary_query() {
    round_trip::<IncludeSummaryQuery>(serde_json::from_str(r#"{"mediaType":"Movie"}"#).unwrap());
}

// 02 §Media GET /include/summary.
#[test]
fn media_include_summary() {
    round_trip::<IncludeSummary>(serde_json::from_str(r#"{"included":12,"total":23}"#).unwrap());
}

// 02 §Media POST /threshold.
#[test]
fn media_threshold() {
    round_trip::<ThresholdRequest>(
        serde_json::from_str(r#"{"mediaType":"Movie","id":7,"hours":24}"#).unwrap(),
    );
}

// 02 §Subtitle POST /all.
#[test]
fn subtitle_all() {
    round_trip::<SubtitleRequest>(serde_json::from_str(r#"{"path":"/movies/Example"}"#).unwrap());
}

// 02 §Media GET /movies.
#[test]
fn paging_movies() {
    round_trip::<PagedResult<MovieResponse>>(serde_json::from_str(r#"{"items":[{"id":7,"radarrId":70,"title":"Example","fileName":"Example.mkv","path":"/movies/Example","dateAdded":"2026-10-18T10:20:30Z","images":[{"id":4,"type":"poster","path":"/MediaCover/poster.jpg","showId":null,"movieId":7}],"subtitles":[{"path":"/movies/Example/en.srt","fileName":"en.srt","language":"en","caption":"English","format":".srt","isEmbedded":false}],"includeInTranslation":true,"translationAgeThreshold":24}],"totalCount":1,"pageNumber":1,"pageSize":20}"#).unwrap());
}

// 02 §Media list query; 09 Q5 ascending is a bool.
#[test]
fn paging_query() {
    round_trip::<ListQuery>(serde_json::from_str(r#"{"searchQuery":"Example","orderBy":"DateAdded","ascending":false,"pageSize":10,"pageNumber":2}"#).unwrap());
}

// 02 §Translate POST /file.
#[test]
fn translate_file() {
    round_trip::<FileTranslationRequest>(serde_json::from_str(r#"{"mediaId":7,"subtitlePath":"/movies/Example/en.srt","subtitleFormat":".srt","sourceLanguage":"en","targetLanguage":"sv","mediaType":"Movie"}"#).unwrap());
}

// 02 §Translate POST /bulk.
#[test]
fn translate_bulk() {
    round_trip::<BulkTranslationRequest>(
        serde_json::from_str(r#"{"mediaIds":[7,8],"targetLanguage":"sv","mediaType":"Show"}"#)
            .unwrap(),
    );
}

// 02 §Translate POST /line.
#[test]
fn translate_line() {
    round_trip::<LineTranslationRequest>(serde_json::from_str(r#"{"subtitleLine":"Hello","sourceLanguage":"en","targetLanguage":"sv","contextLinesBefore":["Before"],"contextLinesAfter":["After"],"translatedLinesBefore":["Före"]}"#).unwrap());
}

// 02 §Translate POST /line optional context.
#[test]
fn translate_line_null_context() {
    round_trip::<LineTranslationRequest>(serde_json::from_str(r#"{"subtitleLine":"","sourceLanguage":"en","targetLanguage":"sv","contextLinesBefore":null,"contextLinesAfter":null,"translatedLinesBefore":null}"#).unwrap());
}

// 02 §Translate POST /line returns a string.
#[test]
fn translate_line_result() {
    round_trip::<LineTranslationResponse>(serde_json::from_str(r#""Hej""#).unwrap());
}

// 02 §Translate POST /content.
#[test]
fn translate_content() {
    round_trip::<ContentTranslationRequest>(serde_json::from_str(r#"{"arrMediaId":90,"title":"Pilot","sourceLanguage":"en","targetLanguage":"sv","mediaType":"Episode","lines":[{"position":1,"line":"Hello"}]}"#).unwrap());
}

// 02 §Translate POST /content response.
#[test]
fn translate_content_result() {
    round_trip::<ContentTranslationResponse>(
        serde_json::from_str(r#"[{"position":1,"line":"Hej"}]"#).unwrap(),
    );
}

// 02 §Translate POST /file response jobId is a request id.
#[test]
fn translate_job() {
    round_trip::<TranslationJobResponse>(serde_json::from_str(r#"{"jobId":42}"#).unwrap());
}

// 02 §Translate GET /languages.
#[test]
fn translate_language() {
    round_trip::<LanguageInfo>(
        serde_json::from_str(r#"{"code":"en","name":"English","targets":[]}"#).unwrap(),
    );
}

// 02 §Translate GET /models.
#[test]
fn translate_models() {
    round_trip::<ModelsResponse>(
        serde_json::from_str(
            r#"{"options":[{"label":"Model","value":"model-id"}],"message":"Available models"}"#,
        )
        .unwrap(),
    );
}

// 02 §Translate GET /models LocalAI response.
#[test]
fn translate_models_empty() {
    round_trip::<ModelsResponse>(serde_json::from_str(r#"{"options":[],"message":null}"#).unwrap());
}

// 02 §Translate GET /models per-service query; 09 decision 10.
#[test]
fn translate_models_query() {
    round_trip::<ModelsQuery>(serde_json::from_str(r#"{"service":"anthropic"}"#).unwrap());
}

// 02 §Translate POST /bulk and /content errors.
#[test]
fn translate_error() {
    round_trip::<TranslationErrorBody>(
        serde_json::from_str(r#"{"error":"Translation failed"}"#).unwrap(),
    );
}

// 02 §Translation requests GET /requests.
#[test]
fn requests_row() {
    round_trip::<TranslationRequest>(serde_json::from_str(r#"{"id":42,"jobId":null,"mediaId":null,"title":"Example","sourceLanguage":"en","targetLanguage":"sv","subtitleToTranslate":null,"translatedSubtitle":null,"mediaType":"Movie","status":"Pending","completedAt":null,"errorMessage":null,"stackTrace":null,"createdAt":"2026-10-18T10:20:30Z","updatedAt":"2026-10-18T10:20:30Z"}"#).unwrap());
}

// 02 §Translation requests GET /{id}.
#[test]
fn requests_detail() {
    round_trip::<TranslationRequestDetail>(serde_json::from_str(r#"{"id":42,"jobId":null,"mediaId":null,"title":"Example","sourceLanguage":"en","targetLanguage":"sv","subtitleToTranslate":null,"translatedSubtitle":null,"mediaType":"Movie","status":"Pending","completedAt":null,"errorMessage":null,"stackTrace":null,"createdAt":"2026-10-18T10:20:30Z","updatedAt":"2026-10-18T10:20:30Z","progress":0,"events":[{"id":1,"status":"Pending","message":null,"createdAt":"2026-10-18T10:20:30Z"}],"lines":[{"position":1,"source":"Hello","target":"Hej","service":null,"startTime":null,"endTime":null}]}"#).unwrap());
}

// 02 §Translation requests GET /{id} Completed.
#[test]
fn requests_completed_detail() {
    round_trip::<TranslationRequestDetail>(serde_json::from_str(r#"{"id":42,"jobId":"queue-job-1","mediaId":7,"title":"Example","sourceLanguage":"en","targetLanguage":"sv","subtitleToTranslate":"/en.srt","translatedSubtitle":"/sv.srt","mediaType":"Movie","status":"Completed","completedAt":"2026-10-18T10:20:30Z","errorMessage":null,"stackTrace":null,"createdAt":"2026-10-18T10:20:30Z","updatedAt":"2026-10-18T10:20:30Z","progress":100,"events":[{"id":1,"status":"Completed","message":"Done","createdAt":"2026-10-18T10:20:30Z"}],"lines":[{"position":1,"source":"Hello","target":"Hej","service":"openai","startTime":1200,"endTime":2400}]}"#).unwrap());
}

// 02 §Translation requests GET /active.
#[test]
fn requests_active() {
    round_trip::<ActiveTranslation>(
        serde_json::from_str(r#"{"mediaId":null,"mediaType":"Episode","status":"InProgress"}"#)
            .unwrap(),
    );
}

// 02 §Translation requests POST /cancel,/remove,/retry,/resume; 09 Q22.
#[test]
fn requests_action() {
    round_trip::<RequestAction>(serde_json::from_str(r#"{"id":42}"#).unwrap());
}

// 02 §Schedule GET /jobs currentState only with lastJobId.
#[test]
fn schedule_job_without_run() {
    round_trip::<RecurringJobStatus>(serde_json::from_str(r#"{"id":"SyncMovieJob","cron":"0 * * * *","queue":"default","jobMethod":"SyncMovieJob","nextExecution":"2026-10-18T10:20:30Z","lastJobId":null,"lastJobState":null,"lastExecution":null,"createdAt":null,"timeZoneId":null,"currentState":null,"isCurrentlyRunning":false,"currentJobId":null}"#).unwrap());
}

// 02 §Schedule GET /jobs Processing.
#[test]
fn schedule_job_processing() {
    round_trip::<RecurringJobStatus>(serde_json::from_str(r#"{"id":"SyncMovieJob","cron":"0 * * * *","queue":"default","jobMethod":"SyncMovieJob","nextExecution":"2026-10-18T10:20:30Z","lastJobId":"job-1","lastJobState":"Processing","lastExecution":"2026-10-18T10:20:30Z","createdAt":"2026-10-18T10:20:30Z","timeZoneId":"UTC","currentState":"Processing","isCurrentlyRunning":true,"currentJobId":"job-1"}"#).unwrap());
}

// 02 §Schedule POST /job/start.
#[test]
fn schedule_start() {
    round_trip::<JobStartRequest>(serde_json::from_str(r#"{"jobName":"SyncMovieJob"}"#).unwrap());
}

// 02 §Webhooks POST /radarr; Q35 optional eventType.
#[test]
fn webhook_radarr() {
    round_trip::<RadarrWebhookPayload>(
        serde_json::from_str(r#"{"movie":{"id":70,"title":"Example"},"eventType":"Download"}"#)
            .unwrap(),
    );
}

// 02 §Webhooks POST /sonarr; Q35 optional eventType.
#[test]
fn webhook_sonarr() {
    round_trip::<SonarrWebhookPayload>(serde_json::from_str(r#"{"series":{"id":60,"title":"Example Show"},"episodes":[{"id":90}],"eventType":"Download"}"#).unwrap());
}

// 02 §Webhooks POST /radarr missing movie is validated by endpoint.
#[test]
fn webhook_missing_movie() {
    round_trip::<RadarrWebhookPayload>(
        serde_json::from_str(r#"{"movie":null,"eventType":null}"#).unwrap(),
    );
}

// 02 §Webhooks POST /sonarr missing series/episodes is validated by endpoint.
#[test]
fn webhook_missing_series() {
    round_trip::<SonarrWebhookPayload>(
        serde_json::from_str(r#"{"series":null,"episodes":null,"eventType":null}"#).unwrap(),
    );
}

// 02 §Mapping GET /get and POST /set.
#[test]
fn mapping_paths() {
    round_trip::<PathMapping>(
        serde_json::from_str(
            r#"{"sourcePath":"/data/movies","destinationPath":"/movies","mediaType":"Movie"}"#,
        )
        .unwrap(),
    );
}

// 02 §Directory GET /get path query.
#[test]
fn directory_query() {
    round_trip::<DirectoryQuery>(serde_json::from_str(r#"{"path":"/movies"}"#).unwrap());
}

// 02 §Directory GET /get response.
#[test]
fn directory_item() {
    round_trip::<DirectoryItem>(
        serde_json::from_str(r#"{"name":"Example","fullPath":"/movies/Example"}"#).unwrap(),
    );
}

// 02 §Statistics GET; 09 Q10 separate languagePairs.
#[test]
fn statistics_counters() {
    round_trip::<Statistics>(serde_json::from_str(r#"{"id":1,"totalLinesTranslated":100,"totalFilesTranslated":2,"totalCharactersTranslated":5000000000,"totalMovies":12,"totalEpisodes":100,"totalSubtitles":30,"translationsByMediaType":{"Movie":2},"translationsByService":{"openai":2},"subtitlesByLanguage":{"en":30},"languagePairs":{"en:sv":2},"createdAt":"2026-10-18T10:20:30Z","updatedAt":"2026-10-18T10:20:30Z"}"#).unwrap());
}

// 02 §Statistics GET /daily/{days}; 07 §Tables UTC midnight.
#[test]
fn statistics_daily() {
    round_trip::<DailyStatistic>(
        serde_json::from_str(r#"{"id":1,"date":"2026-10-18T00:00:00Z","translationCount":2}"#)
            .unwrap(),
    );
}

// 02 §Logs GET /stream.
#[test]
fn logs_entry() {
    round_trip::<LogEntry>(serde_json::from_str(r#"{"logLevel":"Information","message":"Sync complete","timestamp":"2026-10-18T10:20:30Z","category":"Lingarr.Jobs.SyncMovieJob","formattedTime":"10:20:30","formattedDate":"2026-10-18","formattedSource":"SyncMovieJob"}"#).unwrap());
}

// 02 §Request templates GET /defaults.
#[test]
fn templates_defaults() {
    round_trip::<TemplateDefaults>(serde_json::from_str(r#"{"openai_request_template":"{\"model\":\"{{model}}\"}","gemini_request_template":"{\"contents\":[]}"}"#).unwrap());
}

// 02 §Version GET.
#[test]
fn version_check() {
    round_trip::<VersionResponse>(serde_json::from_str(r#"{"newVersion":true,"isDevelopment":false,"currentVersion":"1.0.0","latestVersion":"1.1.0"}"#).unwrap());
}

// 02 §Version latest endpoint.
#[test]
fn version_upstream() {
    round_trip::<LatestVersionResponse>(serde_json::from_str(r#"{"version":"1.1.0"}"#).unwrap());
}

// 02 §Auth errors.
#[test]
fn errors_message() {
    round_trip::<ErrorBody>(serde_json::from_str(r#"{"message":"User not found"}"#).unwrap());
}

// 02 §Authorization model 403.
#[test]
fn errors_onboarding() {
    round_trip::<OnboardingRequiredBody>(
        serde_json::from_str(r#"{"message":"Onboarding required","onboardingRequired":true}"#)
            .unwrap(),
    );
}

// 02 §Authorization model 401.
#[test]
fn errors_auth() {
    round_trip::<AuthRequiredBody>(
        serde_json::from_str(r#"{"message":"Authentication required","authenticated":false}"#)
            .unwrap(),
    );
}

// 03 §Events translation-requests RequestProgress.
#[test]
fn events_request_progress() {
    round_trip::<RequestProgress>(serde_json::from_str(r#"{"id":42,"jobId":null,"completedAt":null,"errorMessage":null,"stackTrace":null,"status":"InProgress","progress":25}"#).unwrap());
}

// 03 §Events translation-requests terminal RequestProgress.
#[test]
fn events_failed_progress() {
    round_trip::<RequestProgress>(serde_json::from_str(r#"{"id":42,"jobId":"job-1","completedAt":"2026-10-18T10:20:30Z","errorMessage":"Provider failed","stackTrace":"trace","status":"Failed","progress":0}"#).unwrap());
}

// 03 §Events translation-requests LineTranslated fallback match.
#[test]
fn events_line_translated() {
    round_trip::<LineTranslated>(serde_json::from_str(r#"{"id":42,"position":1,"source":"Hello","target":"Hej","service":"openai","startTime":1200,"endTime":2400,"matchedSource":"en-US","matchedTarget":"sv-SE","tier":"AliasEquivalent"}"#).unwrap());
}

// 03 §Events translation-requests LineTranslated nulls omitted.
#[test]
fn events_line_without_match() {
    round_trip::<LineTranslated>(serde_json::from_str(r#"{"id":42,"position":1,"source":"Hello","target":"Hej","service":null,"startTime":null,"endTime":null,"matchedSource":null,"matchedTarget":null,"tier":null}"#).unwrap());
}

// 03 §Events translation-requests ActiveTranslations is an array.
#[test]
fn events_active_translations() {
    round_trip::<ActiveTranslations>(
        serde_json::from_str(r#"[{"mediaId":7,"mediaType":"Movie","status":"Pending"}]"#).unwrap(),
    );
}

// 03 §Events setting-updates SettingUpdate.
#[test]
fn events_setting_update() {
    round_trip::<SettingUpdate>(
        serde_json::from_str(r#"{"key":"radarr_settings_completed","value":"true"}"#).unwrap(),
    );
}

// 03 §Events job-progress JobStateUpdated object.
#[test]
fn events_job_state_updated() {
    round_trip::<JobStateUpdated>(
        serde_json::from_str(r#"{"jobId":"TranslationJob","state":"Succeeded"}"#).unwrap(),
    );
}
// 02 §Settings POST /encrypted explicitly accepts Key/Value as well as key/value.
#[test]
fn encrypted_setting_pascal_case() {
    let pascal: EncryptedSettingRequest =
        serde_json::from_value(json!({"Key": "openai_api_key", "Value": "secret"})).unwrap();
    let camel: EncryptedSettingRequest =
        serde_json::from_value(json!({"key": "openai_api_key", "value": "secret"})).unwrap();
    assert_eq!(pascal, camel);
    assert_eq!(
        serde_json::to_value(pascal).unwrap(),
        json!({"key": "openai_api_key", "value": "secret"})
    );
}

// 02 §Mapping accepts names and numbers; 07 §Tables fixes all four media ordinals.
#[test]
fn mapping_numeric_media_types_serialize_as_names() {
    for (ordinal, name, expected) in [
        (0, "Movie", MediaType::Movie),
        (1, "Show", MediaType::Show),
        (2, "Season", MediaType::Season),
        (3, "Episode", MediaType::Episode),
    ] {
        let mapping: PathMapping = serde_json::from_value(json!({
            "sourcePath": "/source", "destinationPath": "/destination", "mediaType": ordinal
        }))
        .unwrap();
        assert_eq!(mapping.media_type, expected);
        assert_eq!(mapping.media_type as i32, ordinal);
        assert_eq!(serde_json::to_value(mapping).unwrap()["mediaType"], name);
        round_trip::<MediaType>(json!(name));
    }
}

// 02 §Mapping; serde must reject invalid names, ordinals, and non-integers.
#[test]
fn invalid_media_types_are_rejected() {
    for invalid in [
        json!(-1),
        json!(4),
        json!(u64::MAX),
        json!(1.5),
        json!("0"),
        json!("Film"),
        json!(null),
        json!(true),
    ] {
        assert!(serde_json::from_value::<MediaType>(invalid).is_err());
    }
}

// 03 §Events RequestProgress; 07 §Tables translation_requests fixes the status ordinals.
#[test]
fn translation_status_names_and_ordinals() {
    for (ordinal, name, status) in [
        (0, "Pending", TranslationStatus::Pending),
        (1, "InProgress", TranslationStatus::InProgress),
        (2, "Completed", TranslationStatus::Completed),
        (3, "Failed", TranslationStatus::Failed),
        (4, "Cancelled", TranslationStatus::Cancelled),
        (5, "Interrupted", TranslationStatus::Interrupted),
    ] {
        assert_eq!(status as i32, ordinal);
        assert_eq!(serde_json::to_value(status).unwrap(), json!(name));
        round_trip::<TranslationStatus>(json!(name));
    }
    assert!(serde_json::from_value::<TranslationStatus>(json!(1)).is_err());
}

// 03 §Events LineTranslated; 07 §Tables translation_request_lines fixes match ordinals.
#[test]
fn match_tier_names_and_ordinals() {
    for (ordinal, name, tier) in [
        (0, "Exact", MatchTier::Exact),
        (1, "AliasEquivalent", MatchTier::AliasEquivalent),
        (2, "ScriptEquivalent", MatchTier::ScriptEquivalent),
        (3, "NeutralEquivalent", MatchTier::NeutralEquivalent),
    ] {
        assert_eq!(tier as i32, ordinal);
        assert_eq!(serde_json::to_value(tier).unwrap(), json!(name));
        round_trip::<MatchTier>(json!(name));
    }
}

// 02 §Schedule GET /jobs; 03 §Events JobStateUpdated, exact string names.
#[test]
fn job_state_names() {
    for name in [
        "Enqueued",
        "Planned",
        "Scheduled",
        "Processing",
        "Succeeded",
        "Failed",
        "Cancelled",
    ] {
        round_trip::<JobState>(json!(name));
    }
}

// 02 §Logs GET /stream, standard log-level names (Information rather than Info).
#[test]
fn log_level_names() {
    for name in [
        "Trace",
        "Debug",
        "Information",
        "Warning",
        "Error",
        "Critical",
        "None",
    ] {
        round_trip::<LogLevel>(json!(name));
    }
}

// 02 §Webhooks, unknown fields from Radarr must be ignored at every nesting level.
#[test]
fn radarr_webhook_unknown_fields_and_optional_event_type() {
    let webhook: RadarrWebhookPayload = serde_json::from_value(json!({
        "movie": {"id": 70, "title": "Example", "tmdbId": 123, "path": "/movies/Example"},
        "movieFile": {"id": 33, "quality": {"name": "HD"}},
        "remoteMovie": {}, "eventType": "Download", "instanceName": "Radarr"
    }))
    .unwrap();
    assert_eq!(
        serde_json::to_value(webhook).unwrap(),
        json!({
            "movie": {"id": 70, "title": "Example"}, "eventType": "Download"
        })
    );
    round_trip::<RadarrWebhookPayload>(json!({"movie": {"id": 70, "title": "Example"}}));
    let missing: RadarrWebhookPayload = serde_json::from_value(json!({})).unwrap();
    assert_eq!(missing, RadarrWebhookPayload::default());
}

// 02 §Webhooks, unknown Sonarr series/episode fields and omitted eventType are valid.
#[test]
fn sonarr_webhook_unknown_fields_and_optional_event_type() {
    let webhook: SonarrWebhookPayload = serde_json::from_value(json!({
        "series": {"id": 60, "title": "Example", "tvdbId": 456, "genres": ["Drama"]},
        "episodes": [{"id": 90, "seasonNumber": 1, "episodeNumber": 1}],
        "episodeFile": {"path": "/shows/Pilot.mkv"}, "isUpgrade": false
    }))
    .unwrap();
    assert_eq!(
        serde_json::to_value(webhook).unwrap(),
        json!({
            "series": {"id": 60, "title": "Example"}, "episodes": [{"id": 90}]
        })
    );
    let missing: SonarrWebhookPayload = serde_json::from_value(json!({})).unwrap();
    assert_eq!(missing, SonarrWebhookPayload::default());
}

// 02 §Translation requests action bodies; 09 Q22 only id is required/read.
#[test]
fn request_actions_accept_full_objects_but_require_id() {
    let full: RequestAction = serde_json::from_value(json!({
        "id": 42, "jobId": "job-1", "title": "Example", "sourceLanguage": "en",
        "targetLanguage": "sv", "subtitleToTranslate": "/en.srt", "mediaType": "Movie",
        "status": "Completed", "createdAt": "2026-10-18T10:20:30Z", "progress": 100,
        "events": [{"status": "Completed"}], "lines": []
    }))
    .unwrap();
    assert_eq!(full, RequestAction { id: 42 });
    assert_eq!(serde_json::to_value(full).unwrap(), json!({"id": 42}));
    assert!(serde_json::from_value::<RequestAction>(json!({"status": "Pending"})).is_err());
}

// 02 §Media list query defaults; 09 Q5 sorting direction stays a plain bool.
#[test]
fn list_query_defaults_and_partial_queries() {
    let default: ListQuery = serde_json::from_value(json!({})).unwrap();
    assert_eq!(default, ListQuery::default());
    assert_eq!(
        serde_json::to_value(default).unwrap(),
        json!({"ascending": true, "pageSize": 20, "pageNumber": 1})
    );
    let query: ListQuery =
        serde_json::from_value(json!({"orderBy": "CreatedAt", "ascending": false})).unwrap();
    assert!(!query.ascending);
    assert_eq!(query.page_size, 20);
    assert_eq!(query.page_number, 1);
}

// 03 §Events, SSE names and topics must match the contract exactly.
#[test]
fn sse_event_names_payloads_and_topics() {
    let examples = [
        (
            "RequestProgress",
            Topic::TranslationRequests,
            json!({"id": 42, "status": "InProgress", "progress": 50}),
        ),
        (
            "LineTranslated",
            Topic::TranslationRequests,
            json!({"id": 42, "position": 1, "source": "Hello", "target": "Hej"}),
        ),
        ("ActiveTranslations", Topic::TranslationRequests, json!([])),
        (
            "SettingUpdate",
            Topic::SettingUpdates,
            json!({"key": "sonarr_settings_completed", "value": "true"}),
        ),
        (
            "JobStateUpdated",
            Topic::JobProgress,
            json!({"jobId": "SyncMovieJob", "state": "Processing"}),
        ),
    ];
    for (name, topic, payload) in examples {
        let envelope = json!({name: payload});
        let event: Event = serde_json::from_value(envelope.clone()).unwrap();
        assert_eq!(event.event_name(), name);
        assert_eq!(event.topic(), topic);
        assert_eq!(serde_json::to_value(event).unwrap(), envelope);
    }
    for topic in [
        Topic::TranslationRequests,
        Topic::SettingUpdates,
        Topic::JobProgress,
    ] {
        round_trip::<Topic>(json!(topic.as_str()));
    }
}

// README §Conventions: ISO-8601 timestamps normalize to UTC and retain fractions.
#[test]
fn timestamps_are_utc_and_preserve_fractional_seconds() {
    let user: UserResponse = serde_json::from_value(json!({
        "id": 1, "username": "admin", "createdAt": "2026-10-18T12:20:30.123456+02:00"
    }))
    .unwrap();
    assert_eq!(
        serde_json::to_value(user).unwrap()["createdAt"],
        "2026-10-18T10:20:30.123456Z"
    );
    assert!(
        serde_json::from_value::<UserResponse>(json!({
            "id": 1, "username": "admin", "createdAt": "invalid"
        }))
        .is_err()
    );
}

// README §Conventions; PascalCase request aliases always emit camelCase.
#[test]
fn pascal_case_request_fields_emit_camel_case() {
    let request: FileTranslationRequest = serde_json::from_value(json!({
        "MediaId": 7, "SubtitlePath": "/en.srt", "SubtitleFormat": ".srt",
        "SourceLanguage": "en", "TargetLanguage": "sv", "MediaType": "Movie"
    }))
    .unwrap();
    assert_eq!(
        serde_json::to_value(request).unwrap(),
        json!({
            "mediaId": 7, "subtitlePath": "/en.srt", "subtitleFormat": ".srt",
            "sourceLanguage": "en", "targetLanguage": "sv", "mediaType": "Movie"
        })
    );
}
