//! Incremental SSE framing over bytes; comments/retry/id do not dispatch events.
use anyhow::{Result, ensure};
#[derive(Debug, PartialEq, Eq)]
pub struct Message {
    pub event: String,
    pub data: String,
}
#[derive(Default)]
pub struct Parser {
    line: Vec<u8>,
    event: String,
    data: Vec<String>,
    cr: bool,
    first: bool,
}
impl Parser {
    pub fn new() -> Self {
        Self {
            first: true,
            ..Self::default()
        }
    }
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Message>> {
        let mut out = Vec::new();
        for &byte in bytes {
            if self.cr {
                self.cr = false;
                if byte == b'\n' {
                    continue;
                }
            }
            if byte == b'\r' || byte == b'\n' {
                self.cr = byte == b'\r';
                let line = String::from_utf8(std::mem::take(&mut self.line))?;
                let line = if self.first {
                    self.first = false;
                    line.trim_start_matches('\u{feff}')
                } else {
                    &line
                };
                if line.is_empty() {
                    if !self.data.is_empty() {
                        out.push(Message {
                            event: if self.event.is_empty() {
                                "message".into()
                            } else {
                                self.event.clone()
                            },
                            data: self.data.join("\n"),
                        });
                    }
                    self.data.clear();
                    self.event.clear();
                } else if !line.starts_with(':') {
                    let (key, value) = line.split_once(':').unwrap_or((line, ""));
                    let value = value.strip_prefix(' ').unwrap_or(value);
                    match key {
                        "event" => self.event = value.into(),
                        "data" => self.data.push(value.into()),
                        _ => {}
                    }
                }
            } else {
                self.line.push(byte);
            }
            ensure!(
                self.line.len() + self.data.iter().map(String::len).sum::<usize>() < 1024 * 1024,
                "SSE frame exceeds 1 MiB"
            );
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multiline_comments_retry_and_chunked_crlf() {
        let bytes = "\u{feff}: ping\r\nretry: 5000\r\nid: 2\r\n\r\nevent: SettingUpdate\r\ndata: {\r\ndata: \"key\":\"café\"}\r\n\r\n";
        let mut parser = Parser::new();
        let mut frames = Vec::new();
        for byte in bytes.as_bytes() {
            frames.extend(parser.push(&[*byte]).unwrap());
        }
        assert_eq!(
            frames,
            vec![Message {
                event: "SettingUpdate".into(),
                data: "{\n\"key\":\"café\"}".into()
            }]
        );
    }
    #[test]
    fn bare_cr_default_event_and_no_dispatch_without_data() {
        let mut parser = Parser::new();
        assert_eq!(
            parser
                .push(b"event: ignored\n\ndata:first\r\rdata:\n\n")
                .unwrap(),
            vec![
                Message {
                    event: "message".into(),
                    data: "first".into()
                },
                Message {
                    event: "message".into(),
                    data: String::new()
                }
            ]
        );
        assert!(parser.push(b"data: incomplete").unwrap().is_empty());
    }
}
