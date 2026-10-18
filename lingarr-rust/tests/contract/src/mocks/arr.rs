//! Radarr and Sonarr v3 mocks (05 §2, 02 §Image proxy).

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use super::data::{self, EPISODES, MOVIES, SERIES};
use super::{MockServer, RecordedRequest, RequestLog};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Radarr,
    Sonarr,
}

struct Mock {
    kind: Kind,
    log: RequestLog,
}

/// Starts the Radarr mock.
pub async fn start_radarr() -> std::io::Result<MockServer> {
    start(Kind::Radarr).await
}

/// Starts the Sonarr mock.
pub async fn start_sonarr() -> std::io::Result<MockServer> {
    start(Kind::Sonarr).await
}

async fn start(kind: Kind) -> std::io::Result<MockServer> {
    let log = RequestLog::default();
    let state = Arc::new(Mock {
        kind,
        log: log.clone(),
    });
    let router = Router::new().fallback(handle).with_state(state);
    MockServer::serve(router, log).await
}

async fn handle(
    State(mock): State<Arc<Mock>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let request = RecordedRequest::new(&method, &uri, &headers, &body);
    mock.log.push(request.clone());

    let expected_key = match mock.kind {
        Kind::Radarr => data::RADARR_API_KEY,
        Kind::Sonarr => data::SONARR_API_KEY,
    };
    let key = request
        .query
        .get("apikey")
        .or_else(|| request.headers.get("x-api-key"));
    if key.map(String::as_str) != Some(expected_key) {
        return (
            StatusCode::UNAUTHORIZED,
            axum::Json(json!({"error": "Unauthorized"})),
        )
            .into_response();
    }
    if method != Method::GET {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }

    let path = request.path.trim_end_matches('/');
    let Some(rest) = path.strip_prefix("/api/v3") else {
        return not_found();
    };
    let segments: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();

    match (mock.kind, segments.as_slice()) {
        (_, ["system", "status"]) => json_response(json!({
            "appName": match mock.kind { Kind::Radarr => "Radarr", Kind::Sonarr => "Sonarr" },
            "version": match mock.kind { Kind::Radarr => "5.8.3.8933", Kind::Sonarr => "4.0.9.2244" },
            "urlBase": "",
        })),
        (_, ["tag"]) => json_response(json!([])),
        (_, ["MediaCover", id, file]) => media_cover(mock.kind, id, file),
        (Kind::Radarr, ["movie"]) => json_response(Value::Array(
            MOVIES.iter().map(data::radarr_movie).collect(),
        )),
        (Kind::Radarr, ["movie", id]) => by_id(id, data::movie, data::radarr_movie),
        (Kind::Radarr, ["moviefile"]) => {
            let movie_id = request
                .query
                .get("movieId")
                .and_then(|v| v.parse::<i64>().ok());
            let files: Vec<Value> = MOVIES
                .iter()
                .filter(|m| movie_id.is_none_or(|id| m.id == id))
                .filter_map(|m| data::movie_file_path(m).map(|p| data::radarr_movie_file(m, &p)))
                .collect();
            json_response(Value::Array(files))
        }
        (Kind::Radarr, ["moviefile", id]) => {
            let movie = id
                .parse::<i64>()
                .ok()
                .and_then(|file_id| MOVIES.iter().find(|m| m.id * 1000 == file_id));
            match movie
                .and_then(|m| data::movie_file_path(m).map(|p| data::radarr_movie_file(m, &p)))
            {
                Some(file) => json_response(file),
                None => not_found(),
            }
        }
        (Kind::Sonarr, ["series"]) => json_response(Value::Array(
            SERIES.iter().map(data::sonarr_series).collect(),
        )),
        (Kind::Sonarr, ["series", id]) => by_id(id, data::series, data::sonarr_series),
        (Kind::Sonarr, ["episode"]) => {
            let series_id = request
                .query
                .get("seriesId")
                .and_then(|v| v.parse::<i64>().ok());
            let season = request
                .query
                .get("seasonNumber")
                .and_then(|v| v.parse::<i64>().ok());
            let Some(series_id) = series_id else {
                return (
                    StatusCode::BAD_REQUEST,
                    axum::Json(json!({"message": "seriesId is missing"})),
                )
                    .into_response();
            };
            let episodes: Vec<Value> = EPISODES
                .iter()
                .filter(|e| e.series_id == series_id && season.is_none_or(|s| e.season == s))
                .map(|e| data::sonarr_episode(e, false))
                .collect();
            json_response(Value::Array(episodes))
        }
        (Kind::Sonarr, ["episode", id]) => {
            by_id(id, data::episode, |e| data::sonarr_episode(e, true))
        }
        (Kind::Sonarr, ["episodefile"]) => {
            let series_id = request
                .query
                .get("seriesId")
                .and_then(|v| v.parse::<i64>().ok());
            let files: Vec<Value> = EPISODES
                .iter()
                .filter(|e| series_id.is_none_or(|id| e.series_id == id))
                .filter_map(|e| {
                    data::episode_file_path(e).map(|p| data::sonarr_episode_file(e, &p))
                })
                .collect();
            json_response(Value::Array(files))
        }
        (Kind::Sonarr, ["episodefile", id]) => {
            let episode = id
                .parse::<i64>()
                .ok()
                .and_then(|file_id| EPISODES.iter().find(|e| e.id * 1000 == file_id));
            match episode
                .and_then(|e| data::episode_file_path(e).map(|p| data::sonarr_episode_file(e, &p)))
            {
                Some(file) => json_response(file),
                None => not_found(),
            }
        }
        _ => not_found(),
    }
}

fn by_id<T: 'static>(
    id: &str,
    find: fn(i64) -> Option<&'static T>,
    render: impl Fn(&T) -> Value,
) -> Response {
    match id.parse::<i64>().ok().and_then(find) {
        Some(item) => json_response(render(item)),
        None => not_found(),
    }
}

fn media_cover(kind: Kind, id: &str, file: &str) -> Response {
    let known = id.parse::<i64>().ok().is_some_and(|id| match kind {
        Kind::Radarr => data::movie(id).is_some(),
        Kind::Sonarr => data::series(id).is_some(),
    });
    if !known || !matches!(file, "poster.jpg" | "fanart.jpg" | "banner.jpg") {
        return not_found();
    }
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, data::COVER_CONTENT_TYPE)
        .body(Body::from(data::COVER_IMAGE))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn json_response(value: Value) -> Response {
    axum::Json(value).into_response()
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        axum::Json(json!({"message": "NotFound"})),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn get(server: &MockServer, path_and_query: &str) -> reqwest::Response {
        reqwest::get(format!("{}{path_and_query}", server.base_url()))
            .await
            .unwrap()
    }

    /// 05 §2: Radarr lists movies at `/api/v3/movie/` with `apikey` in the query; requests are
    /// recorded.
    #[tokio::test]
    async fn radarr_lists_movies_and_records_requests() {
        let server = start_radarr().await.unwrap();
        let response = get(
            &server,
            &format!("/api/v3/movie/?apikey={}", data::RADARR_API_KEY),
        )
        .await;
        assert_eq!(response.status(), 200);
        let movies: Vec<Value> = response.json().await.unwrap();
        assert_eq!(movies.len(), MOVIES.len());
        assert_eq!(movies[0]["title"], "Inception");

        let one = get(
            &server,
            &format!("/api/v3/movie/2?apikey={}", data::RADARR_API_KEY),
        )
        .await;
        assert_eq!(one.json::<Value>().await.unwrap()["title"], "The Matrix");

        let requests = server.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].path, "/api/v3/movie/");
        assert_eq!(requests[0].query["apikey"], data::RADARR_API_KEY);
    }

    /// 05 §2: wrong or missing key → 401; unknown id → 404.
    #[tokio::test]
    async fn radarr_rejects_bad_key_and_unknown_ids() {
        let server = start_radarr().await.unwrap();
        assert_eq!(get(&server, "/api/v3/movie/").await.status(), 401);
        assert_eq!(
            get(&server, "/api/v3/movie/?apikey=wrong").await.status(),
            401
        );
        let missing = get(
            &server,
            &format!("/api/v3/movie/99?apikey={}", data::RADARR_API_KEY),
        )
        .await;
        assert_eq!(missing.status(), 404);
        let status = reqwest::Client::new()
            .get(format!("{}/api/v3/system/status", server.base_url()))
            .header("X-Api-Key", data::RADARR_API_KEY)
            .send()
            .await
            .unwrap();
        assert_eq!(status.json::<Value>().await.unwrap()["appName"], "Radarr");
    }

    /// 05 §2: Sonarr episodes are filtered by series and season; `episode/{id}` embeds the
    /// series and the file path.
    #[tokio::test]
    async fn sonarr_filters_episodes_and_returns_details() {
        let server = start_sonarr().await.unwrap();
        let key = data::SONARR_API_KEY;
        let season: Vec<Value> = get(
            &server,
            &format!("/api/v3/episode?seriesId=10&seasonNumber=1&includeImages=true&apikey={key}"),
        )
        .await
        .json()
        .await
        .unwrap();
        assert_eq!(season.len(), 3);
        let empty: Vec<Value> = get(
            &server,
            &format!("/api/v3/episode?seriesId=11&seasonNumber=0&apikey={key}"),
        )
        .await
        .json()
        .await
        .unwrap();
        assert!(empty.is_empty());
        let detail: Value = get(
            &server,
            &format!("/api/v3/episode/301?includeImages=true&apikey={key}"),
        )
        .await
        .json()
        .await
        .unwrap();
        assert_eq!(detail["series"]["title"], "Dark");
        assert_eq!(
            detail["episodeFile"]["path"],
            "/media/tv/Dark/Season 01/Dark.S01E01.mkv"
        );
        let series: Vec<Value> = get(&server, &format!("/api/v3/series/?apikey={key}"))
            .await
            .json()
            .await
            .unwrap();
        assert_eq!(series.len(), SERIES.len());
    }

    /// 02 §Image proxy: `MediaCover` images are served with their content type; unknown → 404.
    #[tokio::test]
    async fn serves_media_covers() {
        let server = start_sonarr().await.unwrap();
        let key = data::SONARR_API_KEY;
        let image = get(
            &server,
            &format!("/api/v3/MediaCover/10/poster.jpg?apikey={key}"),
        )
        .await;
        assert_eq!(image.status(), 200);
        assert_eq!(
            image.headers()[header::CONTENT_TYPE],
            data::COVER_CONTENT_TYPE
        );
        assert_eq!(image.bytes().await.unwrap().as_ref(), data::COVER_IMAGE);
        let missing = get(
            &server,
            &format!("/api/v3/MediaCover/99/poster.jpg?apikey={key}"),
        )
        .await;
        assert_eq!(missing.status(), 404);
    }
}
