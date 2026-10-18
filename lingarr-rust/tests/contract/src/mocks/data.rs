//! Fixed data set behind the Radarr/Sonarr mocks and the media tree.
//!
//! Upstream paths live under [`RADARR_ROOT`] / [`SONARR_ROOT`], like a real Radarr/Sonarr in a
//! container. The scenarios add path mappings (05 §1) from these roots to the local media tree
//! built by [`crate::media::MediaTree`], which contains exactly the sidecar subtitles listed here
//! (no video files).
//!
//! Note: the first cue of `Inception.2010.en.srt` contains [`crate::mocks::openai::HOLD_MARKER`],
//! which makes the OpenAI mock hold that request; the recorder uses it to keep the single job
//! worker busy while it queues and cancels a second request.

use serde_json::{Value, json};

/// Radarr API key (32 characters, as the Integrations page requires).
pub const RADARR_API_KEY: &str = "c0ffee00c0ffee00c0ffee00c0ffee01";
/// Sonarr API key.
pub const SONARR_API_KEY: &str = "c0ffee00c0ffee00c0ffee00c0ffee02";

/// Root folder of movies as Radarr reports them.
pub const RADARR_ROOT: &str = "/media/movies";
/// Root folder of series as Sonarr reports them.
pub const SONARR_ROOT: &str = "/media/tv";

/// A subtitle file next to a media file.
#[derive(Debug, Clone, Copy)]
pub struct Sidecar {
    pub file_name: &'static str,
    pub content: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct Movie {
    pub id: i64,
    pub title: &'static str,
    pub year: i64,
    /// Folder under the root.
    pub folder: &'static str,
    /// Video file name; `None` means `hasFile: false`.
    pub file: Option<&'static str>,
    pub added: &'static str,
    pub sidecars: &'static [Sidecar],
}

#[derive(Debug, Clone, Copy)]
pub struct Series {
    pub id: i64,
    pub title: &'static str,
    pub folder: &'static str,
    pub added: &'static str,
    pub seasons: &'static [i64],
}

#[derive(Debug, Clone, Copy)]
pub struct Episode {
    pub id: i64,
    pub series_id: i64,
    pub season: i64,
    pub number: i64,
    pub title: &'static str,
    /// Video file name inside the season folder; `None` means `hasFile: false`.
    pub file: Option<&'static str>,
    pub file_added: &'static str,
    pub sidecars: &'static [Sidecar],
}

const SRT_INCEPTION_EN: &str = "1\n00:00:01,000 --> 00:00:03,500\n[hold] We need to go deeper.\n\n2\n00:00:04,000 --> 00:00:06,000\n<i>Dreams feel real while we're in them.</i>\n\n3\n00:00:07,000 --> 00:00:09,500\nYou mustn't be afraid\nto dream a little bigger.\n";
const SRT_INCEPTION_EN_SDH: &str = "1\n00:00:01,000 --> 00:00:03,500\n[MUSIC PLAYING] We need to go deeper.\n\n2\n00:00:04,000 --> 00:00:06,000\nDreams feel real.\n";
const ASS_INCEPTION_FR: &str = "[Script Info]\nScriptType: v4.00+\nWrapStyle: 0\nPlayResY: 288\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Arial,20,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,0,2,10,10,10,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:03.50,Default,,0,0,0,,Il faut aller plus profond.\nDialogue: 0,0:00:04.00,0:00:06.00,Default,,0,0,0,,Les r\u{ea}ves semblent r\u{e9}els.\n";
const SRT_MATRIX_EN: &str = "1\n00:00:02,000 --> 00:00:04,000\nWake up, Neo.\n\n2\n00:00:05,000 --> 00:00:07,000\nThe Matrix has you.\n\n3\n00:00:08,000 --> 00:00:10,000\nFollow the white rabbit.\n";
const SRT_MATRIX_ES_FORCED: &str = "1\n00:00:02,000 --> 00:00:04,000\nDespierta, Neo.\n";
const SRT_ARRIVAL_ENG: &str = "1\n00:00:01,000 --> 00:00:03,000\nLanguage is the foundation of civilization.\n\n2\n00:00:04,000 --> 00:00:06,000\nIt is the glue that holds a people together.\n";
const SRT_ARRIVAL_HI: &str = "1\n00:00:01,000 --> 00:00:03,000\n[SPEAKS HEPTAPOD]\n";
const SRT_BB_S01E01_EN: &str = "1\n00:00:01,000 --> 00:00:03,000\nMy name is Walter Hartwell White.\n\n2\n00:00:04,000 --> 00:00:06,000\nI live at 308 Negra Arroyo Lane.\n";
const SRT_BB_S01E02_EN: &str = "1\n00:00:01,000 --> 00:00:03,000\nChemistry is the study of change.\n\n2\n00:00:04,000 --> 00:00:06,000\nThat is all of life.\n";
const ASS_BB_S01E02_DE: &str = "[Script Info]\nScriptType: v4.00+\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\nStyle: Default,Arial,20,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,0,2,10,10,10,1\n\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:03.00,Default,,0,0,0,,Chemie ist die Lehre vom Wandel.\n";
const SRT_DARK_S01E01_DE: &str =
    "1\n00:00:01,000 --> 00:00:03,000\nWir glauben, dass die Zeit linear ist.\n";
const SRT_DARK_S01E01_EN_CC: &str = "1\n00:00:01,000 --> 00:00:03,000\nWe trust that time is linear.\n\n2\n00:00:04,000 --> 00:00:06,000\n[THUNDER] The end is the beginning.\n";

pub const MOVIES: &[Movie] = &[
    Movie {
        id: 1,
        title: "Inception",
        year: 2010,
        folder: "Inception (2010)",
        file: Some("Inception.2010.mkv"),
        added: "2021-03-04T05:06:07Z",
        sidecars: &[
            Sidecar {
                file_name: "Inception.2010.en.srt",
                content: SRT_INCEPTION_EN,
            },
            Sidecar {
                file_name: "Inception.2010.en.sdh.srt",
                content: SRT_INCEPTION_EN_SDH,
            },
            Sidecar {
                file_name: "Inception.2010.fr.ass",
                content: ASS_INCEPTION_FR,
            },
        ],
    },
    Movie {
        id: 2,
        title: "The Matrix",
        year: 1999,
        folder: "The Matrix (1999)",
        file: Some("The.Matrix.1999.mkv"),
        added: "2020-01-02T03:04:05Z",
        sidecars: &[
            Sidecar {
                file_name: "The.Matrix.1999.en.srt",
                content: SRT_MATRIX_EN,
            },
            Sidecar {
                file_name: "The.Matrix.1999.es.forced.srt",
                content: SRT_MATRIX_ES_FORCED,
            },
        ],
    },
    Movie {
        id: 3,
        title: "Arrival",
        year: 2016,
        folder: "Arrival (2016)",
        file: Some("Arrival.2016.mkv"),
        added: "2022-06-07T08:09:10Z",
        sidecars: &[
            Sidecar {
                file_name: "Arrival.2016.eng.srt",
                content: SRT_ARRIVAL_ENG,
            },
            Sidecar {
                file_name: "Arrival.2016.hi.srt",
                content: SRT_ARRIVAL_HI,
            },
        ],
    },
    Movie {
        id: 4,
        title: "Unreleased Movie",
        year: 2030,
        folder: "Unreleased Movie (2030)",
        file: None,
        added: "2023-01-01T00:00:00Z",
        sidecars: &[],
    },
];

pub const SERIES: &[Series] = &[
    Series {
        id: 10,
        title: "Breaking Bad",
        folder: "Breaking Bad",
        added: "2019-05-06T07:08:09Z",
        seasons: &[1, 2],
    },
    Series {
        id: 11,
        title: "Dark",
        folder: "Dark",
        added: "2020-12-01T00:00:00Z",
        seasons: &[0, 1],
    },
];

pub const EPISODES: &[Episode] = &[
    Episode {
        id: 101,
        series_id: 10,
        season: 1,
        number: 1,
        title: "Pilot",
        file: Some("Breaking.Bad.S01E01.mkv"),
        file_added: "2019-05-07T10:00:00Z",
        sidecars: &[Sidecar {
            file_name: "Breaking.Bad.S01E01.en.srt",
            content: SRT_BB_S01E01_EN,
        }],
    },
    Episode {
        id: 102,
        series_id: 10,
        season: 1,
        number: 2,
        title: "Cat's in the Bag...",
        file: Some("Breaking.Bad.S01E02.mkv"),
        file_added: "2019-05-08T10:00:00Z",
        sidecars: &[
            Sidecar {
                file_name: "Breaking.Bad.S01E02.en.srt",
                content: SRT_BB_S01E02_EN,
            },
            Sidecar {
                file_name: "Breaking.Bad.S01E02.de.ass",
                content: ASS_BB_S01E02_DE,
            },
        ],
    },
    Episode {
        id: 103,
        series_id: 10,
        season: 1,
        number: 3,
        title: "...And the Bag's in the River",
        file: None,
        file_added: "",
        sidecars: &[],
    },
    Episode {
        id: 201,
        series_id: 10,
        season: 2,
        number: 1,
        title: "Seven Thirty-Seven",
        file: None,
        file_added: "",
        sidecars: &[],
    },
    Episode {
        id: 301,
        series_id: 11,
        season: 1,
        number: 1,
        title: "Secrets",
        file: Some("Dark.S01E01.mkv"),
        file_added: "2020-12-02T00:00:00Z",
        sidecars: &[
            Sidecar {
                file_name: "Dark.S01E01.de.srt",
                content: SRT_DARK_S01E01_DE,
            },
            Sidecar {
                file_name: "Dark.S01E01.en.cc.srt",
                content: SRT_DARK_S01E01_EN_CC,
            },
        ],
    },
];

/// Season folder name used by the data set (`Season 01`).
pub fn season_folder(season: i64) -> String {
    format!("Season {season:02}")
}

pub fn movie(id: i64) -> Option<&'static Movie> {
    MOVIES.iter().find(|m| m.id == id)
}

pub fn series(id: i64) -> Option<&'static Series> {
    SERIES.iter().find(|s| s.id == id)
}

pub fn episode(id: i64) -> Option<&'static Episode> {
    EPISODES.iter().find(|e| e.id == id)
}

fn images(kind: &str, id: i64) -> Value {
    json!([
        {"coverType": "poster", "url": format!("/MediaCover/{id}/poster.jpg?lastWrite=638000000000000000"), "remoteUrl": format!("https://image.example/{kind}/{id}/poster.jpg")},
        {"coverType": "fanart", "url": format!("/MediaCover/{id}/fanart.jpg?lastWrite=638000000000000000"), "remoteUrl": format!("https://image.example/{kind}/{id}/fanart.jpg")}
    ])
}

/// Upstream path of a movie's video file.
pub fn movie_file_path(movie: &Movie) -> Option<String> {
    movie
        .file
        .map(|file| format!("{RADARR_ROOT}/{}/{file}", movie.folder))
}

/// Upstream path of an episode's video file.
pub fn episode_file_path(episode: &Episode) -> Option<String> {
    let series = series(episode.series_id)?;
    episode.file.map(|file| {
        format!(
            "{SONARR_ROOT}/{}/{}/{file}",
            series.folder,
            season_folder(episode.season)
        )
    })
}

/// Radarr v3 `movie` resource.
pub fn radarr_movie(movie: &Movie) -> Value {
    let mut value = json!({
        "id": movie.id,
        "title": movie.title,
        "year": movie.year,
        "path": format!("{RADARR_ROOT}/{}", movie.folder),
        "rootFolderPath": RADARR_ROOT,
        "added": movie.added,
        "hasFile": movie.file.is_some(),
        "monitored": true,
        "tags": [],
        "images": images("movie", movie.id),
    });
    if let Some(path) = movie_file_path(movie) {
        value["movieFileId"] = json!(movie.id * 1000);
        value["movieFile"] = radarr_movie_file(movie, &path);
    }
    value
}

/// Radarr v3 `moviefile` resource.
pub fn radarr_movie_file(movie: &Movie, path: &str) -> Value {
    json!({
        "id": movie.id * 1000,
        "movieId": movie.id,
        "relativePath": movie.file,
        "path": path,
        "size": 1_000_000,
        "dateAdded": movie.added,
    })
}

/// Sonarr v3 `series` resource.
pub fn sonarr_series(series: &Series) -> Value {
    let seasons: Vec<Value> = series
        .seasons
        .iter()
        .map(|number| json!({"seasonNumber": number, "monitored": true}))
        .collect();
    json!({
        "id": series.id,
        "title": series.title,
        "path": format!("{SONARR_ROOT}/{}", series.folder),
        "rootFolderPath": SONARR_ROOT,
        "added": series.added,
        "seasonFolder": true,
        "monitored": true,
        "tags": [],
        "seasons": seasons,
        "images": images("series", series.id),
    })
}

/// Sonarr v3 `episode` resource; `detail` adds the embedded `series` and `episodeFile` that
/// `episode/{id}` returns.
pub fn sonarr_episode(episode: &Episode, detail: bool) -> Value {
    let file_id = episode.file.map(|_| episode.id * 1000);
    let mut value = json!({
        "id": episode.id,
        "seriesId": episode.series_id,
        "seasonNumber": episode.season,
        "episodeNumber": episode.number,
        "title": episode.title,
        "hasFile": episode.file.is_some(),
        "episodeFileId": file_id.unwrap_or(0),
        "monitored": true,
    });
    if detail {
        if let Some(series) = series(episode.series_id) {
            value["series"] = sonarr_series(series);
        }
        if let Some(path) = episode_file_path(episode) {
            value["episodeFile"] = sonarr_episode_file(episode, &path);
        }
    }
    value
}

/// Sonarr v3 `episodefile` resource.
pub fn sonarr_episode_file(episode: &Episode, path: &str) -> Value {
    json!({
        "id": episode.id * 1000,
        "seriesId": episode.series_id,
        "seasonNumber": episode.season,
        "path": path,
        "size": 500_000,
        "dateAdded": episode.file_added,
    })
}

/// Bytes served for every known `MediaCover` image (a 1×1 GIF).
pub const COVER_IMAGE: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xff, 0xff, 0xff, 0x21, 0xf9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x01, 0x00, 0x00, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3b,
];
/// Content type of [`COVER_IMAGE`].
pub const COVER_CONTENT_TYPE: &str = "image/gif";

#[cfg(test)]
mod tests {
    use super::*;

    /// 05 §2: a movie without a file has no `movieFile`; one with a file reports its path.
    #[test]
    fn movie_resources_follow_has_file() {
        let with_file = radarr_movie(movie(1).unwrap());
        assert_eq!(with_file["hasFile"], true);
        assert_eq!(
            with_file["movieFile"]["path"],
            "/media/movies/Inception (2010)/Inception.2010.mkv"
        );
        let without = radarr_movie(movie(4).unwrap());
        assert_eq!(without["hasFile"], false);
        assert!(without.get("movieFile").is_none());
    }

    /// 05 §2: `episode/{id}` embeds the series and the episode file.
    #[test]
    fn episode_detail_embeds_series_and_file() {
        let detail = sonarr_episode(episode(101).unwrap(), true);
        assert_eq!(detail["series"]["id"], 10);
        assert_eq!(
            detail["episodeFile"]["path"],
            "/media/tv/Breaking Bad/Season 01/Breaking.Bad.S01E01.mkv"
        );
        let list_item = sonarr_episode(episode(101).unwrap(), false);
        assert!(list_item.get("series").is_none());
    }

    #[test]
    fn api_keys_are_32_characters() {
        // 01 S1: the Integrations page only saves 32-character keys.
        assert_eq!(RADARR_API_KEY.len(), 32);
        assert_eq!(SONARR_API_KEY.len(), 32);
    }
}
