//! Tail the detached core's log file into the log tab.
//!
//! Once the core is detached there is no stdout pipe to read, so its output
//! goes to `<config>/logs/core.log` and this task follows that file: it
//! back-fills the recent chunk so a reattached session still shows history, then
//! polls for appended bytes. A shrinking file means the core was restarted and
//! the log rotated, so the offset is reset.

use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::time::Duration;

use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::model::LogLine;
use crate::protocol::Event;

/// How much history is loaded when the UI attaches.
const BACKFILL_BYTES: u64 = 96 * 1024;
/// Poll interval for new bytes.
const POLL: Duration = Duration::from_millis(250);
/// Guard against a line that never ends.
const MAX_PENDING: usize = 256 * 1024;

/// Follow `path` until the returned handle is aborted.
pub fn tail(path: PathBuf, events: mpsc::UnboundedSender<Event>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut offset = match std::fs::metadata(&path) {
            Ok(meta) => meta.len().saturating_sub(BACKFILL_BYTES),
            Err(_) => 0,
        };
        let mut pending = String::new();
        let mut first_chunk = true;
        loop {
            if let Ok(meta) = std::fs::metadata(&path) {
                let len = meta.len();
                if len < offset {
                    // The core restarted: the log was rotated or truncated.
                    offset = 0;
                    pending.clear();
                    first_chunk = true;
                }
                if len > offset {
                    if let Some(chunk) = read_from(&path, offset) {
                        offset += chunk.len() as u64;
                        let text = String::from_utf8_lossy(&chunk).to_string();
                        pending.push_str(&text);
                        if first_chunk && offset > BACKFILL_BYTES {
                            // Drop the partial line the back-fill started in.
                            if let Some(index) = pending.find('\n') {
                                pending.drain(..=index);
                            }
                        }
                        first_chunk = false;
                        while let Some(index) = pending.find('\n') {
                            let line: String = pending.drain(..=index).collect();
                            let line = line.trim_end_matches(['\r', '\n']);
                            if line.trim().is_empty() {
                                continue;
                            }
                            if events.send(Event::Log(LogLine::core(line))).is_err() {
                                return;
                            }
                        }
                        if pending.len() > MAX_PENDING {
                            pending.clear();
                        }
                    }
                }
            }
            tokio::time::sleep(POLL).await;
        }
    })
}

fn read_from(path: &std::path::Path, offset: u64) -> Option<Vec<u8>> {
    let mut file = std::fs::File::open(path).ok()?;
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut buffer = Vec::new();
    file.read_to_end(&mut buffer).ok()?;
    Some(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn backfills_and_follows_new_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("core.log");
        std::fs::write(
            &path,
            "time=\"t\" level=info msg=\"old line\"\ntime=\"t\" level=warn msg=\"second\"\n",
        )
        .unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let handle = tail(path.clone(), tx);
        let mut seen = Vec::new();
        while let Ok(event) = tokio::time::timeout(Duration::from_millis(400), rx.recv()).await {
            let Some(Event::Log(line)) = event else {
                break;
            };
            seen.push(line.text);
            if seen.len() == 2 {
                break;
            }
        }
        assert_eq!(
            seen.len(),
            2,
            "back-fill should replay both lines: {seen:?}"
        );

        // Append a line with a trailing partial fragment.
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        file.write_all(b"time=\"t\" level=error msg=\"new line\"\npartial")
            .unwrap();
        file.flush().unwrap();

        let event = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("a line should arrive")
            .unwrap();
        match event {
            Event::Log(line) => assert!(line.text.contains("new line"), "{}", line.text),
            _ => panic!("unexpected event"),
        }
        handle.abort();
    }

    #[tokio::test]
    async fn a_missing_file_is_waited_for() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("later.log");
        let (tx, mut rx) = mpsc::unbounded_channel();
        let handle = tail(path.clone(), tx);
        tokio::time::sleep(Duration::from_millis(300)).await;
        std::fs::write(&path, "time=\"t\" level=info msg=\"appeared\"\n").unwrap();
        let event = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("a line should arrive")
            .unwrap();
        assert!(matches!(event, Event::Log(_)));
        handle.abort();
    }
}
