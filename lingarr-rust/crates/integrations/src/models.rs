//! Consumed upstream fields only; unknown JSON fields are ignored (05 §2).
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationImage {
    pub cover_type: Option<String>,
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct RadarrMovieFile {
    pub path: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RadarrMovie {
    pub id: i32,
    pub title: String,
    #[serde(default)]
    pub path: String,
    pub root_folder_path: Option<String>,
    pub added: String,
    pub has_file: bool,
    #[serde(default)]
    pub movie_file: Option<RadarrMovieFile>,
    pub images: Option<Vec<IntegrationImage>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SonarrShow {
    pub id: i32,
    pub title: String,
    pub path: String,
    pub added: Option<String>,
    #[serde(default)]
    pub season_folder: bool,
    pub root_folder_path: Option<String>,
    #[serde(default)]
    pub seasons: Vec<SonarrSeason>,
    pub images: Option<Vec<IntegrationImage>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SonarrSeason {
    pub season_number: i32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SonarrEpisode {
    pub id: i32,
    pub episode_number: i32,
    pub title: String,
    pub season_number: i32,
    pub has_file: bool,
    pub series: Option<SonarrShow>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SonarrEpisodeFile {
    pub path: Option<String>,
    pub date_added: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SonarrEpisodePath {
    #[serde(default)]
    pub episode_file: SonarrEpisodeFile,
}
