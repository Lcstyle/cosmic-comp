/// Diagnostic logging for pointer focus investigation.
/// Writes to /tmp/cosmic-comp-pointer-focus.log
/// Enable by setting COSMIC_POINTER_DIAG=1 env var.

use std::sync::atomic::{AtomicBool, Ordering};

static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn init() {
    ENABLED.store(std::env::var("COSMIC_POINTER_DIAG").is_ok(), Ordering::Relaxed);
}

pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn log(tag: &str, msg: &str) {
    if !is_enabled() {
        return;
    }
    use std::io::Write;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("/tmp/cosmic-comp-pointer-focus.log")
        .and_then(|mut f| writeln!(f, "[{now}][{tag}] {msg}"));
}
