//! Input validators (01 G8) and the settings save rules (01 G7).
//!
//! Pure functions, tested natively. The input components in [`crate::components::inputs`]
//! and [`crate::state::settings`] use them.

use serde_json::Value;

/// A client-side validator (01 G8).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Validator {
    /// Anything is valid.
    #[default]
    None,
    /// A numeric string, like JavaScript `!isNaN(Number(value))`.
    Number,
    /// Length (in characters) within `min..=max`.
    Length { min: usize, max: Option<usize> },
    /// `^(http|https)://host(:port)?(/path)?`.
    Url,
    /// Five cron fields, month/day name aliases allowed, no seconds.
    Cron,
}

impl Validator {
    /// `Length` with only a minimum.
    pub const fn min_length(min: usize) -> Self {
        Self::Length { min, max: None }
    }

    /// Validates `value`: `Ok(())` or the default error message.
    pub fn validate(&self, value: &str) -> Result<(), String> {
        let valid = match self {
            Self::None => true,
            Self::Number => is_number(value),
            Self::Length { min, max } => {
                let len = value.chars().count();
                len >= *min && max.is_none_or(|max| len <= max)
            }
            Self::Url => is_url(value),
            Self::Cron => is_cron(value),
        };
        if valid {
            Ok(())
        } else {
            Err(self.default_message())
        }
    }

    /// The message shown when no custom one is given.
    pub fn default_message(&self) -> String {
        match self {
            Self::None => String::new(),
            Self::Number => "Please enter a valid number".to_owned(),
            Self::Length { min, max } => match max {
                Some(max) => format!("Length must be between {min} and {max}"),
                None => format!("Length must be between {min} and ∞"),
            },
            Self::Url => "Invalid URL".to_owned(),
            Self::Cron => "Invalid cron expression, use https://crontab.guru or other tools to \
                           generate a valid expression"
                .to_owned(),
        }
    }
}

/// JavaScript `Number(value)` is not `NaN`: blank is 0, surrounding whitespace is ignored,
/// `Infinity` and `0x`/`0o`/`0b` integers are numbers.
pub fn is_number(value: &str) -> bool {
    let v = value.trim();
    if v.is_empty() {
        return true;
    }
    let unsigned = v.strip_prefix(['+', '-']).unwrap_or(v);
    if unsigned == "Infinity" {
        return true;
    }
    // Rust accepts `inf`, `nan`, `infinity` in any case; JavaScript doesn't.
    if unsigned
        .chars()
        .any(|c| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E'))
    {
        let radix = |p: &str, r: u32| {
            v.strip_prefix(p)
                .is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_digit(r)))
        };
        return radix("0x", 16)
            || radix("0X", 16)
            || radix("0o", 8)
            || radix("0O", 8)
            || radix("0b", 2)
            || radix("0B", 2);
    }
    v.parse::<f64>().is_ok_and(|n| !n.is_nan())
}

/// `^(http://|https://)[\w-]+(\.[\w-]+)*(:\d+)?(/.*)?$`, the original client's pattern.
pub fn is_url(value: &str) -> bool {
    let Some(rest) = value
        .strip_prefix("http://")
        .or_else(|| value.strip_prefix("https://"))
    else {
        return false;
    };
    let (authority, _path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if authority.contains('\n') {
        return false;
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    let word = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    host.split('.').all(word)
        && port.is_none_or(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

/// Five-field cron (minute, hour, day of month, month, day of week) as accepted by the
/// original client (`cron-validator` with `seconds: false, alias: true, allowBlankDay: true`):
/// lists, ranges, steps, `*`, month/day names, and `?` in a day field.
pub fn is_cron(value: &str) -> bool {
    let fields: Vec<&str> = value.split_whitespace().collect();
    if fields.len() != 5 {
        return false;
    }
    let (dom, dow) = (fields[2], fields[4]);
    // `?` is a blank day: allowed in one day field only.
    if dom == "?" && dow == "?" {
        return false;
    }
    cron_field(fields[0], 0, 59, &[])
        && cron_field(fields[1], 0, 23, &[])
        && (dom == "?" || cron_field(dom, 1, 31, &[]))
        && cron_field(fields[3], 1, 12, &MONTHS)
        && (dow == "?" || cron_field(dow, 0, 7, &DAYS))
}

fn cron_field(field: &str, min: u32, max: u32, aliases: &[&str]) -> bool {
    field
        .split(',')
        .all(|part| cron_part(part, min, max, aliases))
}

fn cron_part(part: &str, min: u32, max: u32, aliases: &[&str]) -> bool {
    let (range, step) = match part.split_once('/') {
        Some((range, step)) => (range, Some(step)),
        None => (part, None),
    };
    if let Some(step) = step
        && step.parse::<u32>().map_or(true, |s| s == 0 || s > max)
    {
        return false;
    }
    if range == "*" {
        return true;
    }
    let value = |s: &str| -> Option<u32> {
        if let Ok(n) = s.parse::<u32>() {
            return (min..=max).contains(&n).then_some(n);
        }
        let lower = s.to_ascii_lowercase();
        // Month names start at 1, day names at 0.
        aliases
            .iter()
            .position(|a| *a == lower)
            .map(|i| i as u32 + min)
    };
    match range.split_once('-') {
        Some((from, to)) => matches!((value(from), value(to)), (Some(a), Some(b)) if a <= b),
        None => value(range).is_some(),
    }
}

/// Integration URL settings whose trailing `/` is stripped before saving (01 G7).
pub const URL_SETTINGS: &[&str] = &["radarr_url", "sonarr_url"];

/// The value stored locally for `key` (01 G7: radarr/sonarr URLs lose trailing `/`).
pub fn normalize_setting(key: &str, value: &str) -> String {
    if URL_SETTINGS.contains(&key) {
        value.trim_end_matches('/').to_owned()
    } else {
        value.to_owned()
    }
}

/// The value to send for an autosaved setting, or `None` when it must not be sent (01 G7):
/// invalid values are kept locally only.
pub fn value_to_save(key: &str, value: &str, valid: bool) -> Option<String> {
    valid.then(|| normalize_setting(key, value))
}

/// An array-valued JSON setting is saved only when every object in it has every field
/// non-empty (01 G7). Non-arrays are always complete; an array with a non-object is not.
pub fn json_setting_complete(value: &Value) -> bool {
    let Value::Array(items) = value else {
        return true;
    };
    items.iter().all(|item| match item {
        Value::Object(fields) => fields
            .values()
            .all(|v| !matches!(v, Value::Null) && v.as_str() != Some("")),
        _ => false,
    })
}

/// The JSON text to save for a JSON setting, or `None` (01 G7).
pub fn json_value_to_save(value: &Value, valid: bool) -> Option<String> {
    (valid && json_setting_complete(value)).then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // 01 G8 `number`: numeric string (JavaScript `Number()` semantics).
    #[test]
    fn number_validator() {
        for ok in [
            "0", "12", " 7 ", "-3", "+4", "1.5", ".5", "1e3", "", "Infinity", "0x1F",
        ] {
            assert!(is_number(ok), "{ok:?}");
        }
        for bad in ["abc", "1,5", "12px", "NaN", "inf", "0x", "1 2"] {
            assert!(!is_number(bad), "{bad:?}");
        }
        assert_eq!(
            Validator::Number.validate("x"),
            Err("Please enter a valid number".into())
        );
    }

    // 01 G8 `string`: min/max length.
    #[test]
    fn length_validator() {
        let username = Validator::min_length(2);
        assert!(username.validate("ab").is_ok());
        assert!(username.validate("a").is_err());
        assert!(username.validate("").is_err());
        let api_key = Validator::Length {
            min: 32,
            max: Some(32),
        };
        assert!(api_key.validate(&"k".repeat(32)).is_ok());
        assert!(api_key.validate(&"k".repeat(33)).is_err());
        assert_eq!(
            Validator::min_length(4).validate("abc"),
            Err("Length must be between 4 and ∞".into())
        );
        // characters, not bytes
        assert!(Validator::min_length(2).validate("éé").is_ok());
    }

    // 01 G8 `url`: ^(http|https)://host(:port)?(/path)?
    #[test]
    fn url_validator() {
        for ok in [
            "http://radarr:7878",
            "https://radarr.example.com",
            "http://192.168.1.10:8989/sonarr",
            "http://my_host-1/",
            "https://x.y/path?q=1",
        ] {
            assert!(is_url(ok), "{ok}");
        }
        for bad in [
            "radarr:7878",
            "ftp://radarr",
            "http://",
            "http://host:",
            "http://host:abc",
            "http://.host",
            "http://host..x",
            "http://ho st",
            " http://host",
        ] {
            assert!(!is_url(bad), "{bad}");
        }
    }

    // 01 G8 `cron`: 5 fields, aliases allowed, no seconds.
    #[test]
    fn cron_validator() {
        for ok in [
            "0 4 * * *",
            "*/15 * * * *",
            "0 0 1 jan *",
            "0 0 * * MON-FRI",
            "0 0 ? * 1",
            "0 0 1 * ?",
            "5,10,15 1-3 1-31/2 1-12 0-7",
            "  0   4 * * *  ",
        ] {
            assert!(is_cron(ok), "{ok}");
        }
        for bad in [
            "0 4 * *",
            "0 0 4 * * *",
            "60 * * * *",
            "* 24 * * *",
            "* * 0 * *",
            "* * * 13 *",
            "* * * * 8",
            "*/0 * * * *",
            "5-1 * * * *",
            "* * ? * ?",
            "@daily",
            "a * * * *",
            "",
        ] {
            assert!(!is_cron(bad), "{bad}");
        }
    }

    // 01 G7: radarr/sonarr URLs have trailing `/` stripped; invalid values aren't sent.
    #[test]
    fn save_rules_for_strings() {
        assert_eq!(
            normalize_setting("radarr_url", "http://r:7878//"),
            "http://r:7878"
        );
        assert_eq!(normalize_setting("sonarr_url", "http://s/"), "http://s");
        assert_eq!(
            normalize_setting("local_ai_endpoint", "http://x/"),
            "http://x/"
        );
        assert_eq!(
            value_to_save("radarr_url", "http://r/", true).as_deref(),
            Some("http://r")
        );
        assert_eq!(value_to_save("radarr_url", "not a url", false), None);
    }

    // 01 G7: array-valued JSON settings are only saved when every object field is non-empty.
    #[test]
    fn save_rules_for_json_arrays() {
        let complete = json!([{"sourcePath": "/a", "destinationPath": "/b", "mediaType": "Movie"}]);
        assert!(json_setting_complete(&complete));
        assert_eq!(
            json_value_to_save(&json!([{"name": "English", "code": "en"}]), true).as_deref(),
            Some(r#"[{"code":"en","name":"English"}]"#)
        );
        assert!(!json_setting_complete(
            &json!([{"name": "English", "code": ""}])
        ));
        assert!(!json_setting_complete(
            &json!([{"name": null, "code": "en"}])
        ));
        assert!(!json_setting_complete(&json!(["openai"])));
        assert!(json_setting_complete(&json!([])));
        assert!(json_setting_complete(&json!("x")));
        assert_eq!(json_value_to_save(&complete, false), None);
        assert_eq!(json_value_to_save(&json!([{"code": ""}]), true), None);
    }
}
