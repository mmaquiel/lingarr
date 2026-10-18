//! The media hash of the subtitle processor (05 §5 step 4).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use sha2::{Digest, Sha256};

/// The string hashed by [`media_hash`] (05 §5 step 4):
/// `join("|", sorted paths) + "|" + join(",", sorted sources) + "|" + join(",", sorted
/// targets) + "|" + ignore_captions`.
///
/// Sorting is ordinal (byte order); source and target codes are sets, so duplicates are
/// removed. `ignore_captions` is the raw setting value (`"true"`/`"false"`).
pub fn media_hash_input<P, S, T>(
    subtitle_paths: &[P],
    source_codes: &[S],
    target_codes: &[T],
    ignore_captions: &str,
) -> String
where
    P: AsRef<str>,
    S: AsRef<str>,
    T: AsRef<str>,
{
    fn sorted<X: AsRef<str>>(items: &[X], dedup: bool) -> Vec<&str> {
        let mut v: Vec<&str> = items.iter().map(AsRef::as_ref).collect();
        v.sort_unstable();
        if dedup {
            v.dedup();
        }
        v
    }
    format!(
        "{}|{}|{}|{}",
        sorted(subtitle_paths, false).join("|"),
        sorted(source_codes, true).join(","),
        sorted(target_codes, true).join(","),
        ignore_captions
    )
}

/// `Base64(SHA256(media_hash_input(..)))`, stored in `movies/episodes.media_hash` (05 §5
/// step 4). Standard base64 with padding.
pub fn media_hash<P, S, T>(
    subtitle_paths: &[P],
    source_codes: &[S],
    target_codes: &[T],
    ignore_captions: &str,
) -> String
where
    P: AsRef<str>,
    S: AsRef<str>,
    T: AsRef<str>,
{
    let input = media_hash_input(subtitle_paths, source_codes, target_codes, ignore_captions);
    STANDARD.encode(Sha256::digest(input.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // 05 §5 step 4: input composition, worked out by hand from the formula.
    #[test]
    fn hash_input_formula() {
        let input = media_hash_input(
            &["/m/Movie.nl.srt", "/m/Movie.en.srt"],
            &["en"],
            &["fr", "de", "fr"],
            "false",
        );
        assert_eq!(input, "/m/Movie.en.srt|/m/Movie.nl.srt|en|de,fr|false");
        let empty: [&str; 0] = [];
        assert_eq!(media_hash_input(&empty, &empty, &empty, "true"), "|||true");
    }

    // 05 §5 step 4: SHA-256 + standard base64, pinned with published SHA-256 vectors
    // (FIPS 180-2 "abc"; the empty string).
    #[test]
    fn hash_encoding_vectors() {
        assert_eq!(
            STANDARD.encode(Sha256::digest(b"abc")),
            "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="
        );
        assert_eq!(
            STANDARD.encode(Sha256::digest(b"")),
            "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU="
        );
        let h = media_hash(&["/m/a.srt"], &["en"], &["nl"], "false");
        assert_eq!(h, STANDARD.encode(Sha256::digest(b"/m/a.srt|en|nl|false")));
        assert_eq!(h.len(), 44);
        // order-independent
        assert_eq!(
            media_hash(&["b", "a"], &["x", "y"], &["z"], "true"),
            media_hash(&["a", "b"], &["y", "x"], &["z"], "true")
        );
    }
}
