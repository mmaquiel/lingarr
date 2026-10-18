use std::{path::Path, process::Stdio, time::Duration};

use futures::future::BoxFuture;
use serde::Deserialize;
use tokio::process::Command;

/// A subtitle stream reported by ffprobe, in container order (05 §3.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtitleStream {
    /// Absolute container stream index used by `-map 0:N` (05 §3.2).
    pub index: u32,
    /// Codec name, e.g. `subrip`, `ass` or `ssa` (05 §3.2).
    pub codec: String,
    /// Raw language tag; validation belongs to the catalog (05 §3.2, §8).
    pub language: String,
}

/// Process/probe failures isolated by the media service (05 §3.2).
#[derive(Debug, thiserror::Error)]
pub enum FfmpegError {
    /// A required executable was not on PATH (05 §3.2).
    #[error("{0} is not on PATH")]
    MissingBinary(&'static str),
    /// A process could not start or its output could not be read (05 §3.2).
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// A child exceeded its configured time limit (05 §3.2).
    #[error("{0} timed out")]
    Timeout(&'static str),
    /// A child exited unsuccessfully; stderr is included (05 §3.2).
    #[error("{program} failed ({status:?}): {stderr}")]
    Failed {
        /// Executable that failed (05 §3.2).
        program: &'static str,
        /// Exit code, absent if killed by a signal (05 §3.2).
        status: Option<i32>,
        /// Captured diagnostic output (05 §3.2).
        stderr: String,
    },
    /// ffprobe returned malformed JSON (05 §3.2).
    #[error("Invalid ffprobe output: {0}")]
    InvalidProbe(#[from] serde_json::Error),
}

/// Injectable process boundary; futures must be safe to run concurrently (05 §3.2–3).
pub trait FfmpegRunner: Send + Sync {
    /// Probe subtitle streams in their original order (05 §3.2).
    fn probe<'a>(
        &'a self,
        mkv: &'a Path,
    ) -> BoxFuture<'a, Result<Vec<SubtitleStream>, FfmpegError>>;

    /// Extract one stream to the supplied output file (05 §3.2).
    fn extract<'a>(
        &'a self,
        mkv: &'a Path,
        index: u32,
        output: &'a Path,
    ) -> BoxFuture<'a, Result<(), FfmpegError>>;
}

/// Real `tokio::process` runner with piped diagnostics and kill-on-drop (05 §3.2).
/// Defaults to 60 seconds for probes and one hour for extraction, including
/// output collection. Extraction has a stall guard rather than a media size limit.
#[derive(Debug, Clone)]
pub struct ProcessFfmpegRunner {
    probe_timeout: Duration,
    extraction_timeout: Duration,
}

impl Default for ProcessFfmpegRunner {
    fn default() -> Self {
        Self::new(Duration::from_secs(60), Duration::from_secs(60 * 60))
    }
}

impl ProcessFfmpegRunner {
    /// Set separate ffprobe and ffmpeg timeouts, including output collection (05 §3.2).
    pub const fn new(probe_timeout: Duration, extraction_timeout: Duration) -> Self {
        Self {
            probe_timeout,
            extraction_timeout,
        }
    }

    async fn run(
        &self,
        program: &'static str,
        mut command: Command,
    ) -> Result<Vec<u8>, FfmpegError> {
        command
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                FfmpegError::MissingBinary(program)
            } else {
                FfmpegError::Io(error)
            }
        })?;
        // Drain both pipes concurrently so verbose children cannot deadlock.
        let mut stdout = child.stdout.take().expect("piped stdout");
        let mut stderr = child.stderr.take().expect("piped stderr");
        let mut out = Vec::new();
        let mut err = Vec::new();
        let timeout = if program == "ffprobe" {
            self.probe_timeout
        } else {
            self.extraction_timeout
        };
        let result = tokio::time::timeout(timeout, async {
            use tokio::io::AsyncReadExt;
            let (status, _, _) = tokio::try_join!(
                child.wait(),
                stdout.read_to_end(&mut out),
                stderr.read_to_end(&mut err)
            )?;
            Ok::<_, std::io::Error>(status)
        })
        .await;
        match result {
            Ok(Ok(status)) if status.success() => Ok(out),
            Ok(Ok(status)) => {
                let stderr = String::from_utf8_lossy(&err).into_owned();
                tracing::warn!(program, ?status, %stderr, "Subtitle process failed");
                Err(FfmpegError::Failed {
                    program,
                    status: status.code(),
                    stderr,
                })
            }
            Ok(Err(error)) => {
                tracing::warn!(program, %error, stderr = %String::from_utf8_lossy(&err), "Subtitle process I/O failed");
                let _ = child.kill().await;
                Err(error.into())
            }
            Err(_) => {
                let _ = child.kill().await;
                tracing::warn!(program, stderr = %String::from_utf8_lossy(&err), "Subtitle process timed out");
                Err(FfmpegError::Timeout(program))
            }
        }
    }
}

#[derive(Deserialize)]
struct Probe {
    streams: Vec<ProbeStream>,
}

#[derive(Deserialize)]
struct ProbeStream {
    index: u32,
    #[serde(default)]
    codec_type: String,
    #[serde(default)]
    codec_name: String,
    #[serde(default)]
    tags: Tags,
}

#[derive(Default, Deserialize)]
struct Tags {
    #[serde(default)]
    language: String,
}

fn parse_probe(bytes: &[u8]) -> Result<Vec<SubtitleStream>, FfmpegError> {
    Ok(serde_json::from_slice::<Probe>(bytes)?
        .streams
        .into_iter()
        .filter(|s| s.codec_type == "subtitle")
        .map(|s| SubtitleStream {
            index: s.index,
            codec: s.codec_name,
            language: s.tags.language,
        })
        .collect())
}

impl FfmpegRunner for ProcessFfmpegRunner {
    fn probe<'a>(
        &'a self,
        mkv: &'a Path,
    ) -> BoxFuture<'a, Result<Vec<SubtitleStream>, FfmpegError>> {
        Box::pin(async move {
            let mut command = Command::new("ffprobe");
            command.args(["-v", "error", "-show_streams", "-of", "json"]);
            command.arg(mkv);
            parse_probe(&self.run("ffprobe", command).await?)
        })
    }

    fn extract<'a>(
        &'a self,
        mkv: &'a Path,
        index: u32,
        output: &'a Path,
    ) -> BoxFuture<'a, Result<(), FfmpegError>> {
        Box::pin(async move {
            let mut command = Command::new("ffmpeg");
            command.arg("-i").arg(mkv);
            command.args(["-map", &format!("0:{index}"), "-y"]);
            command.arg(output);
            self.run("ffmpeg", command).await?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 05 §3.2: ignore non-subtitle streams, tolerate absent optional tags/codecs.
    #[test]
    fn probe_json() {
        let streams = parse_probe(
            br#"{"streams":[
            {"index":0,"codec_type":"video","codec_name":"h264"},
            {"index":1,"codec_type":"subtitle","codec_name":"subrip","tags":{"language":"eng"}},
            {"index":2,"codec_type":"subtitle"}
        ]}"#,
        )
        .unwrap();
        assert_eq!(streams.len(), 2);
        assert_eq!(streams[0].index, 1);
        assert_eq!(streams[0].language, "eng");
        assert_eq!(streams[1].language, "");
        assert!(parse_probe(b"not json").is_err());
        assert!(parse_probe(b"{}").is_err());
    }

    // 05 §3.2: process failures include stderr and timeouts kill the child.
    #[cfg(unix)]
    #[tokio::test]
    async fn failures_and_timeouts() {
        let runner =
            ProcessFfmpegRunner::new(Duration::from_millis(100), Duration::from_millis(100));
        let mut command = Command::new("sh");
        command.args(["-c", "printf diagnostic >&2; exit 7"]);
        match runner.run("sh", command).await.unwrap_err() {
            FfmpegError::Failed { status, stderr, .. } => {
                assert_eq!(status, Some(7));
                assert_eq!(stderr, "diagnostic");
            }
            error => panic!("{error}"),
        }
        let mut command = Command::new("sh");
        command.args(["-c", "exec sleep 10"]);
        assert!(matches!(
            runner.run("sh", command).await,
            Err(FfmpegError::Timeout("sh"))
        ));
        assert!(matches!(
            runner
                .run("absent", Command::new("/nonexistent/lingarr-ffmpeg"))
                .await,
            Err(FfmpegError::MissingBinary("absent"))
        ));
    }

    // 05 §3.2: extraction may outlive the probe limit while retaining its own guard.
    #[cfg(unix)]
    #[tokio::test]
    async fn separate_probe_and_extraction_timeouts() {
        let defaults = ProcessFfmpegRunner::default();
        assert_eq!(defaults.probe_timeout, Duration::from_secs(60));
        assert_eq!(defaults.extraction_timeout, Duration::from_secs(60 * 60));

        let runner = ProcessFfmpegRunner::new(Duration::from_millis(100), Duration::from_secs(5));
        let mut probe = Command::new("sh");
        probe.args(["-c", "exec sleep 10"]);
        assert!(matches!(
            runner.run("ffprobe", probe).await,
            Err(FfmpegError::Timeout("ffprobe"))
        ));

        let mut extract = Command::new("sh");
        extract.args(["-c", "sleep 0.3; printf extracted"]);
        let started = tokio::time::Instant::now();
        assert_eq!(runner.run("ffmpeg", extract).await.unwrap(), b"extracted");
        assert!(started.elapsed() > runner.probe_timeout);

        let mut hung_extract = Command::new("sh");
        hung_extract.args(["-c", "exec sleep 10"]);
        let runner = ProcessFfmpegRunner::new(Duration::from_secs(5), Duration::from_millis(100));
        assert!(matches!(
            runner.run("ffmpeg", hung_extract).await,
            Err(FfmpegError::Timeout("ffmpeg"))
        ));
    }
}
