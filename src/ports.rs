//! Inbound port pre-flight checks.
//!
//! Binding a listener is the only reliable way to know whether a port is free,
//! and finding out *before* spawning the core turns a cryptic
//! "listen tcp 127.0.0.1:7890: bind: address already in use" exit into a clear,
//! actionable message. This matters in practice: another proxy client (or a
//! previous instance) may already hold the mixed port.

/// `true` when nothing is listening on `port` on the loopback interface.
pub fn is_free(port: u16) -> bool {
    std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
}

/// Wait up to `timeout` for `port` to become bindable again.
///
/// A just-stopped core can hold the socket for a few hundred milliseconds, so a
/// restart must give it that moment instead of failing the pre-flight check.
///
/// Async on purpose: the controller awaits this inside its command loop, and a
/// blocking sleep there would freeze every other command and timer for the
/// whole wait.
pub async fn wait_free(port: u16, timeout: std::time::Duration) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if is_free(port) {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    }
}

/// Human readable summary for diagnostics: `free` or `in use`.
pub fn describe(port: u16) -> &'static str {
    if is_free(port) { "free" } else { "in use" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bound_port_is_reported_as_taken() {
        // The direction the pre-flight check depends on: a listener held by
        // someone else must never be reported as free.
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(!is_free(port));
        assert_eq!(describe(port), "in use");
    }

    #[test]
    fn the_probe_does_not_keep_the_port() {
        // Checking must not occupy the port itself, otherwise the core could
        // not bind it afterwards.
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let _ = is_free(port);
        std::net::TcpListener::bind(("127.0.0.1", port)).expect("the probe must release the port");
    }

    #[tokio::test]
    async fn waiting_gives_a_just_released_port_a_moment() {
        // A port that stays bound has to time out, and one that is released
        // just after the check has to be picked up: that is the restart case.
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(
            !wait_free(port, std::time::Duration::from_millis(150)).await,
            "a held port must not be reported as free"
        );
        drop(listener);
        assert!(
            wait_free(port, std::time::Duration::from_secs(2)).await,
            "the released port must become bindable"
        );
    }
}
