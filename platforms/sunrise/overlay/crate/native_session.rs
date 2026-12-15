//! No Game references cross the public/native boundary. A full-profile adapter
//! registers its stateless cleanup function before touching any native state.
use std::sync::{OnceLock, atomic::{AtomicBool, Ordering}};

#[derive(Default)]
struct NativeSession {
    cleanup: OnceLock<(fn(), fn())>,
    active: AtomicBool,
    disabled: AtomicBool,
}

impl NativeSession {
    fn enter(&self, cleanup: fn(), flush: fn()) {
        self.cleanup.get_or_init(|| (cleanup, flush));
        self.active.store(true, Ordering::Release);
    }

    fn clear(&self) {
        if self.active.swap(false, Ordering::AcqRel) {
            if let Some((cleanup, _)) = self.cleanup.get() { cleanup(); }
        }
    }

    fn frame(&self, enabled: bool) {
        // Native helpers can still be called while disabled. Never run the
        // disk-backed reset on every frame, even if a helper rearmed it.
        let disabled = !enabled;
        if self.disabled.swap(disabled, Ordering::AcqRel) != disabled {
            self.clear();
        }
    }

    fn finish(&self) {
        // Logout normally comes first. Map and chat workers survive session reset.
        if let Some((_, flush)) = self.cleanup.get() { flush(); }
    }
}

static SESSION: NativeSession = NativeSession {
    cleanup: OnceLock::new(),
    active: AtomicBool::new(false),
    disabled: AtomicBool::new(false),
};

pub fn enter(cleanup: fn(), flush: fn()) { SESSION.enter(cleanup, flush); }
pub fn clear() { SESSION.clear(); }
pub fn frame(enabled: bool) { SESSION.frame(enabled); }
pub fn finish() { SESSION.finish(); }

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn disabled_frames_do_not_repeat_native_store_teardown() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        let session = NativeSession::default();
        for _ in 0..10 {
            session.enter(|| { CALLS.fetch_add(1, Ordering::Relaxed); }, || {});
            session.frame(false);
        }
        assert_eq!(CALLS.load(Ordering::Relaxed), 1);
        session.frame(true);
        session.frame(true);
        assert_eq!(CALLS.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn only_a_session_that_ran_native_controllers_needs_cleanup() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        static FLUSHES: AtomicUsize = AtomicUsize::new(0);
        let session = NativeSession::default();
        session.clear();
        for expected in 1..=2 {
            for _ in 0..4 {
                session.enter(|| { CALLS.fetch_add(1, Ordering::Relaxed); },
                              || { FLUSHES.fetch_add(1, Ordering::Relaxed); });
            }
            session.clear();
            session.clear();
            assert_eq!(CALLS.load(Ordering::Relaxed), expected);
        }
        assert_eq!(FLUSHES.load(Ordering::Relaxed), 0);
        session.finish();
        assert_eq!(FLUSHES.load(Ordering::Relaxed), 1);
    }
}
