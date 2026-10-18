//! Process configuration (08 §Environment variables).

use anyhow::{Context, Result, bail, ensure};
use std::{net::SocketAddr, path::PathBuf};

pub use crate::startup::db::DbConfig;

#[derive(Clone)]
pub struct Config {
    pub listen_addr: String,
    pub base_path: Option<String>,
    pub max_concurrent_jobs: usize,
    pub database: DbConfig,
    pub encryption_keys: PathBuf,
    pub subtitle_cache_root: PathBuf,
    pub web_root: PathBuf,
    pub version: String,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Inject a lookup so tests never mutate the process environment.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let value = |key, default: &str| lookup(key).unwrap_or_else(|| default.to_owned());
        let listen_addr = match lookup("LISTEN_ADDR") {
            Some(addr) => {
                ensure!(valid_authority(&addr), "LISTEN_ADDR must be host:port");
                addr
            }
            None => match lookup("ASPNETCORE_URLS") {
                None => "0.0.0.0:9876".to_owned(),
                Some(url) => {
                    let authority = url.strip_prefix("http://").unwrap_or_default();
                    let authority = authority.strip_suffix('/').unwrap_or(authority);
                    let authority = authority
                        .strip_prefix("+:")
                        .or_else(|| authority.strip_prefix("*:"))
                        .map_or_else(|| authority.to_owned(), |port| format!("0.0.0.0:{port}"));
                    ensure!(
                        valid_authority(&authority),
                        "ASPNETCORE_URLS must be a single http://<host>:<port> URL"
                    );
                    authority
                }
            },
        };
        let base_path = value("BASE_PATH", "").trim_end_matches('/').to_owned();
        ensure!(
            base_path.is_empty() || base_path.starts_with('/'),
            "BASE_PATH must start with /"
        );
        // These characters would become router patterns or aren't URL path characters.
        ensure!(
            !base_path.chars().any(|c| c.is_whitespace()
                || c.is_control()
                || matches!(c, '{' | '}' | '*' | '?' | '#' | '\\')),
            "BASE_PATH must be a literal URL path prefix"
        );
        let max_concurrent_jobs = value("MAX_CONCURRENT_JOBS", "1")
            .parse::<usize>()
            .context("MAX_CONCURRENT_JOBS must be an integer >= 1")?;
        ensure!(max_concurrent_jobs >= 1, "MAX_CONCURRENT_JOBS must be >= 1");

        let database = match value("DB_CONNECTION", "sqlite")
            .to_ascii_lowercase()
            .as_str()
        {
            "sqlite" => {
                let path = PathBuf::from(value("SQLITE_DB_PATH", "local.db"));
                ensure!(
                    !path.as_os_str().is_empty(),
                    "SQLITE_DB_PATH must not be empty"
                );
                DbConfig::Sqlite {
                    path: if path.is_absolute() {
                        path
                    } else {
                        PathBuf::from("/app/config").join(path)
                    },
                }
            }
            "postgres" | "postgresql" => {
                let host = value("DB_HOST", "Lingarr.Postgres");
                ensure!(
                    valid_host(&host),
                    "DB_HOST must be a hostname or bracketed IPv6 address"
                );
                let port = value("DB_PORT", "5432")
                    .parse::<u16>()
                    .context("DB_PORT must be a valid port")?;
                ensure!(port != 0, "DB_PORT must be >= 1");
                let required = |key| -> Result<String> {
                    let v = lookup(key)
                        .filter(|v| !v.is_empty())
                        .with_context(|| format!("{key} is required for PostgreSQL"))?;
                    Ok(encode_component(&v))
                };
                let database = required("DB_DATABASE")?;
                let username = required("DB_USERNAME")?;
                let password = required("DB_PASSWORD")?;
                DbConfig::Postgres {
                    url: format!("postgres://{username}:{password}@{host}:{port}/{database}"),
                }
            }
            "mysql" | "mariadb" => bail!(
                "DB_CONNECTION=mysql is unsupported: 09 decision 15 supports SQLite and PostgreSQL only"
            ),
            _ => bail!("DB_CONNECTION must be sqlite, postgres or postgresql (09 decision 15)"),
        };
        if lookup("DB_HANGFIRE_SQLITE_PATH").is_some() {
            tracing::debug!(
                "Ignoring DB_HANGFIRE_SQLITE_PATH: jobs use the application database (09 decision 3)"
            );
        }
        Ok(Self {
            listen_addr,
            base_path: (!base_path.is_empty()).then_some(base_path),
            max_concurrent_jobs,
            database,
            encryption_keys: value("ENCRYPTION_KEYS", "/app/config/keys").into(),
            subtitle_cache_root: value("SubtitleCache__RootPath", "/app/subtitle-cache").into(),
            web_root: value("WEB_ROOT", "/app/web").into(),
            version: value("VERSION", "0.0.0-dev"),
        })
    }
}

fn valid_host(host: &str) -> bool {
    if host.starts_with('[') && host.ends_with(']') {
        return host[1..host.len() - 1]
            .parse::<std::net::Ipv6Addr>()
            .is_ok();
    }
    !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

fn valid_authority(addr: &str) -> bool {
    addr.parse::<SocketAddr>().is_ok()
        || addr
            .rsplit_once(':')
            .is_some_and(|(host, port)| valid_host(host) && port.parse::<u16>().is_ok())
}

/// Encode credentials and the database name without an extra URL dependency.
fn encode_component(value: &str) -> String {
    use std::fmt::Write;
    let mut encoded = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(b));
        } else {
            write!(encoded, "%{b:02X}").expect("writing to a String cannot fail");
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(vars: &[(&str, &str)]) -> Result<Config> {
        Config::from_lookup(|key| {
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.to_string())
        })
    }

    // 08 §Environment variables and §Deployment: defaults and every non-DB variable.
    #[test]
    fn defaults_and_overrides() {
        let c = parse(&[]).unwrap();
        assert_eq!(c.listen_addr, "0.0.0.0:9876");
        assert_eq!(c.base_path, None);
        assert_eq!(c.max_concurrent_jobs, 1);
        assert_eq!(c.encryption_keys, PathBuf::from("/app/config/keys"));
        assert_eq!(c.subtitle_cache_root, PathBuf::from("/app/subtitle-cache"));
        assert_eq!(c.web_root, PathBuf::from("/app/web"));
        assert_eq!(c.version, "0.0.0-dev");
        assert!(
            matches!(c.database, DbConfig::Sqlite {path} if path == std::path::Path::new("/app/config/local.db"))
        );
        let c = parse(&[
            ("LISTEN_ADDR", "localhost:1234"),
            ("BASE_PATH", "/lingarr///"),
            ("MAX_CONCURRENT_JOBS", "4"),
            ("ENCRYPTION_KEYS", "/Config/KEYS"),
            ("SubtitleCache__RootPath", "/cache"),
            ("WEB_ROOT", "/web"),
            ("VERSION", "1.2.3"),
            ("DB_HANGFIRE_SQLITE_PATH", "/ignored"),
        ])
        .unwrap();
        assert_eq!(c.listen_addr, "localhost:1234");
        assert_eq!(c.base_path.as_deref(), Some("/lingarr"));
        assert_eq!(c.max_concurrent_jobs, 4);
        assert_eq!(c.encryption_keys, PathBuf::from("/Config/KEYS"));
        assert_eq!(c.subtitle_cache_root, PathBuf::from("/cache"));
        assert_eq!(c.web_root, PathBuf::from("/web"));
        assert_eq!(c.version, "1.2.3");
    }

    // 08 §Environment variables: ASPNETCORE_URLS is a strict fallback alias.
    #[test]
    fn listen_alias() {
        for (url, expected) in [
            ("http://+:9876", "0.0.0.0:9876"),
            ("http://*:80/", "0.0.0.0:80"),
            ("http://localhost:123", "localhost:123"),
            ("http://[::1]:9876", "[::1]:9876"),
        ] {
            assert_eq!(
                parse(&[("ASPNETCORE_URLS", url)]).unwrap().listen_addr,
                expected
            );
        }
        for url in [
            "",
            "https://localhost:443",
            "http://localhost",
            "http://x:80;http://y:80",
            "http://x:80/path",
            "http://x:80?query",
            "http://user@x:80",
            "http://x:99999",
            "http://:80",
            "http://x:80//",
        ] {
            assert!(parse(&[("ASPNETCORE_URLS", url)]).is_err(), "{url}");
        }
        assert_eq!(
            parse(&[
                ("ASPNETCORE_URLS", "invalid"),
                ("LISTEN_ADDR", "127.0.0.1:0")
            ])
            .unwrap()
            .listen_addr,
            "127.0.0.1:0"
        );
        for addr in [
            "",
            "http://localhost:80",
            "localhost",
            "localhost:no",
            "*:80",
        ] {
            assert!(parse(&[("LISTEN_ADDR", addr)]).is_err());
        }
    }

    // 08 §Environment variables: trim BASE_PATH, reject malformed configuration.
    #[test]
    fn base_path_and_workers() {
        for path in ["", "/", "///"] {
            assert!(parse(&[("BASE_PATH", path)]).unwrap().base_path.is_none());
        }
        for path in ["lingarr", "/{capture}", "/x?y", "/x\ny"] {
            assert!(parse(&[("BASE_PATH", path)]).is_err());
        }
        for count in ["0", "-1", "", "no", "999999999999999999999999"] {
            assert!(parse(&[("MAX_CONCURRENT_JOBS", count)]).is_err());
        }
    }

    // 08 §Environment variables; 09 decision 15: DB paths, engines, connection parts.
    #[test]
    fn databases() {
        for (input, expected) in [
            ("nested/app.db", "/app/config/nested/app.db"),
            ("/tmp/app.db", "/tmp/app.db"),
        ] {
            let c = parse(&[("SQLITE_DB_PATH", input)]).unwrap();
            assert!(
                matches!(c.database, DbConfig::Sqlite {path} if path == std::path::Path::new(expected))
            );
        }
        for engine in ["postgres", "postgresql"] {
            let c = parse(&[
                ("DB_CONNECTION", engine),
                ("DB_DATABASE", "db/name"),
                ("DB_USERNAME", "user@host"),
                ("DB_PASSWORD", "P:@?#/ %é"),
            ])
            .unwrap();
            assert!(
                matches!(c.database, DbConfig::Postgres {url} if url == "postgres://user%40host:P%3A%40%3F%23%2F%20%25%C3%A9@Lingarr.Postgres:5432/db%2Fname")
            );
        }
        let vars = [
            ("DB_CONNECTION", "postgres"),
            ("DB_HOST", "[::1]"),
            ("DB_PORT", "6543"),
            ("DB_DATABASE", "app"),
            ("DB_USERNAME", "u"),
            ("DB_PASSWORD", "p"),
        ];
        assert!(
            matches!(parse(&vars).unwrap().database, DbConfig::Postgres {url} if url == "postgres://u:p@[::1]:6543/app")
        );
        for missing in ["DB_DATABASE", "DB_USERNAME", "DB_PASSWORD"] {
            let subset: Vec<_> = vars
                .iter()
                .copied()
                .filter(|(key, _)| *key != missing)
                .collect();
            assert!(parse(&subset).err().unwrap().to_string().contains(missing));
        }
        for (key, value) in [
            ("DB_PORT", "0"),
            ("DB_PORT", "99999"),
            ("DB_PORT", "no"),
            ("DB_HOST", "host/evil"),
            ("DB_PASSWORD", ""),
        ] {
            let mut bad = vars.to_vec();
            bad.iter_mut().find(|(k, _)| *k == key).unwrap().1 = value;
            assert!(parse(&bad).is_err());
        }
        let err = parse(&[("DB_CONNECTION", "mysql")])
            .err()
            .unwrap()
            .to_string();
        assert!(err.contains("mysql") && err.contains("09 decision 15"));
        assert!(parse(&[("DB_CONNECTION", "unknown")]).is_err());
        assert!(parse(&[("SQLITE_DB_PATH", "")]).is_err());
    }
}
