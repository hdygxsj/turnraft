//! Cooperative interruption for single-operation CLI processes.
use std::sync::atomic::{AtomicBool, Ordering};

pub(crate) fn request_stop() {
    STOP.store(true, Ordering::SeqCst);
}

static STOP: AtomicBool = AtomicBool::new(false);
pub fn stopped() -> bool {
    STOP.load(Ordering::SeqCst)
}

/// Install only for a CLI command that polls stopped() at safe boundaries.
#[cfg(unix)]
pub fn watch_interrupts() {
    extern "C" fn interrupt(_: libc::c_int) {
        request_stop();
    }
    // SAFETY: the handler performs only an atomic store. The desktop uses its
    // own exit callback and never installs this CLI-only handler.
    unsafe {
        for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            libc::signal(signal, interrupt as *const () as libc::sighandler_t);
        }
    }
}
