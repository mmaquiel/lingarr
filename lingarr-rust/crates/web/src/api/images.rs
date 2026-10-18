//! `/api/image` (02 §Image proxy). Images are loaded by `<img src>`, so this module only
//! builds URLs.

use lingarr_types::media::ImageResponse;

/// Which arr the image comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageSource {
    Movie,
    Show,
}

impl ImageSource {
    const fn segment(self) -> &'static str {
        match self {
            Self::Movie => "movie",
            Self::Show => "show",
        }
    }
}

/// `{baseURI}api/image/{movie|show}{imagePath}` (01 G5).
pub fn url(source: ImageSource, image_path: &str) -> String {
    crate::base::api_url(&image_path_route(source, image_path))
}

/// The poster of a movie or show (`type == "poster"`), as an image URL.
pub fn poster_url(source: ImageSource, images: &[ImageResponse]) -> Option<String> {
    images
        .iter()
        .find(|i| i.image_type == "poster")
        .map(|i| url(source, &i.path))
}

fn image_path_route(source: ImageSource, image_path: &str) -> String {
    format!(
        "api/image/{}/{}",
        source.segment(),
        image_path.trim_start_matches('/')
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // 02 §Image proxy / 01 G5: `/api/image/{type}{imagePath}`.
    #[test]
    fn image_routes() {
        assert_eq!(
            image_path_route(ImageSource::Movie, "/MediaCover/1/poster.jpg"),
            "api/image/movie/MediaCover/1/poster.jpg"
        );
        assert_eq!(
            image_path_route(ImageSource::Show, "MediaCover/2/poster.jpg"),
            "api/image/show/MediaCover/2/poster.jpg"
        );
    }
}
