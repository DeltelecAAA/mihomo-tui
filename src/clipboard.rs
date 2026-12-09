//! Clipboard output via OSC 52 with a best-effort local fallback.
//!
//! OSC 52 works across SSH and inside modern terminals (Windows Terminal,
//! iTerm2, Kitty, Alacritty, WezTerm, foot, Ghostty) without extra crates.
//! When `TMUX` is set, the escape is wrapped in a DCS passthrough sequence.

use std::io::Write;
use std::process::{Command, Stdio};

/// Upper bound on text pushed through OSC 52 so a huge buffer cannot choke a
/// terminal's escape parser.
pub const MAX_COPY_BYTES: usize = 64 * 1024;

/// Standard RFC 4648 base64 encoder (no external dependency needed).
pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Build the OSC 52 escape sequence for `text`.
///
/// Wraps in tmux DCS passthrough when `in_tmux` is true.
pub fn osc52_sequence(text: &str, in_tmux: bool) -> String {
    let bytes = text.as_bytes();
    let capped = if bytes.len() > MAX_COPY_BYTES {
        &bytes[..MAX_COPY_BYTES]
    } else {
        bytes
    };
    let encoded = base64_encode(capped);
    if in_tmux {
        format!("\x1bPtmux;\x1b\x1b]52;c;{encoded}\x07\x1b\\")
    } else {
        format!("\x1b]52;c;{encoded}\x07")
    }
}

/// Emit OSC 52 to `writer` and flush.
pub fn write_osc52<W: Write>(writer: &mut W, text: &str, in_tmux: bool) -> std::io::Result<()> {
    let seq = osc52_sequence(text, in_tmux);
    writer.write_all(seq.as_bytes())?;
    writer.flush()
}

/// Copy `text` to the clipboard using OSC 52 on stdout, plus a non-blocking
/// best-effort fallback to the platform clipboard utility.
pub fn copy_to_clipboard(text: &str) {
    if text.is_empty() {
        return;
    }
    let in_tmux = std::env::var_os("TMUX").is_some();
    let mut stdout = std::io::stdout();
    let _ = write_osc52(&mut stdout, text, in_tmux);

    let payload = text.to_string();
    std::thread::spawn(move || {
        let _ = copy_via_platform_tool(&payload);
    });
}

fn copy_via_platform_tool(text: &str) -> bool {
    let candidates: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("pbcopy", &[])]
    } else if cfg!(target_os = "windows") {
        &[("clip", &[])]
    } else {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ]
    };
    for (program, args) in candidates {
        let Ok(mut child) = Command::new(program)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        if child.wait().is_ok_and(|status| status.success()) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc4648_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_encode("香港 01".as_bytes()), "6aaZ5rivIDAx");
    }

    #[test]
    fn osc52_sequence_wraps_plain_and_tmux() {
        assert_eq!(osc52_sequence("hello", false), "\x1b]52;c;aGVsbG8=\x07");
        assert_eq!(
            osc52_sequence("hello", true),
            "\x1bPtmux;\x1b\x1b]52;c;aGVsbG8=\x07\x1b\\"
        );
    }

    #[test]
    fn osc52_respects_size_cap() {
        let huge = "a".repeat(MAX_COPY_BYTES + 1024);
        let seq = osc52_sequence(&huge, false);
        assert!(seq.len() < MAX_COPY_BYTES * 2);
    }
}
