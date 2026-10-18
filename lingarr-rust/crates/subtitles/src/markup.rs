use regex::Regex;
use std::sync::LazyLock;

static DRAWING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)\\[pP][0-9].*?\\[pP][0-9]").unwrap());
static BRACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{.*?\}").unwrap());
static HTML: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<.*?>").unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s{2,}").unwrap());
// Rust regex has no lookahead. Consuming the final whitespace/end is equivalent
// here because this pattern is used only as a predicate (05 §9.2).
static VECTOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^[mlcbsnMLCBSN](?:\s+(?:[mlcbsnMLCBSN]|[+-]?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)){2,}(?:\s|$)",
    )
    .unwrap()
});

/// Remove drawing blocks, tags, escaped spaces and vector residue, in that order
/// (05 §9.2). A missing input is represented by an empty string in Rust.
pub fn remove_markup(text: &str) -> String {
    if text.trim().is_empty() {
        return String::new();
    }
    let text = DRAWING.replace_all(text, "");
    let text = BRACES.replace_all(&text, "");
    let text = HTML.replace_all(&text, "");
    let text = text
        .replace("\\N", " ")
        .replace("\\n", " ")
        .replace("\\h", " ")
        .replace("\\t", " ")
        .replace('\t', " ");
    let text = SPACES.replace_all(&text, " ");
    let result = text.trim();
    if VECTOR.is_match(result) {
        String::new()
    } else {
        result.to_owned()
    }
}
