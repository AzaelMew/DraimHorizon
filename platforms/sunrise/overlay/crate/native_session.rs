//! No Game references cross the public/native boundary. A full-profile adapter
//! registers its stateless cleanup function before touching any native state.
use std::sync::{OnceLock, atomic::{AtomicBool, Ordering}};

#[derive(Default)]
struct NativeSession {
    cleanup: OnceLock<fn()>,
    active: AtomicBool,
}

impl NativeSession {
    fn enter(&self, cleanup: fn()) {
        self.cleanup.get_or_init(|| cleanup);
        self.active.store(true, Ordering::Release);
    }

    fn clear(&self) {
        if self.active.swap(false, Ordering::AcqRel) {
            if let Some(cleanup) = self.cleanup.get() { cleanup(); }
        }
    }
}

static SESSION: NativeSession = NativeSession {
    cleanup: OnceLock::new(),
    active: AtomicBool::new(false),
};

pub fn enter(cleanup: fn()) { SESSION.enter(cleanup); }
pub fn clear() { SESSION.clear(); }

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn only_a_session_that_ran_native_controllers_needs_cleanup() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        let session = NativeSession::default();
        session.clear();
        for expected in 1..=2 {
            for _ in 0..4 {
                session.enter(|| { CALLS.fetch_add(1, Ordering::Relaxed); });
            }
            session.clear();
            session.clear();
            assert_eq!(CALLS.load(Ordering::Relaxed), expected);
        }
    }
}
