//! Minimal Ctrl-C (`SIGINT`) / `SIGTERM` stop flag without external crates.

use std::sync::atomic::{AtomicBool, Ordering};

static STOPPED: AtomicBool = AtomicBool::new(false);

pub fn stopped() -> bool {
    STOPPED.load(Ordering::Relaxed)
}

#[cfg(unix)]
mod imp {
    use super::STOPPED;
    use std::sync::atomic::Ordering;

    const SIGINT: i32 = 2;
    const SIGTERM: i32 = 15;

    extern "C" {
        fn signal(sig: i32, handler: usize) -> usize;
    }

    extern "C" fn on_signal(_: i32) {
        STOPPED.store(true, Ordering::SeqCst);
    }

    pub struct Guard {
        prev_int: usize,
        prev_term: usize,
    }

    impl Guard {
        pub fn install() -> Guard {
            STOPPED.store(false, Ordering::SeqCst);
            let h = on_signal as *const () as usize;
            // SAFETY: `on_signal` only performs an async-signal-safe atomic store.
            let prev_int = unsafe { signal(SIGINT, h) };
            let prev_term = unsafe { signal(SIGTERM, h) };
            Guard { prev_int, prev_term }
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            // SAFETY: restoring the previously registered signal handlers.
            unsafe {
                signal(SIGINT, self.prev_int);
                signal(SIGTERM, self.prev_term);
            }
        }
    }
}

#[cfg(not(unix))]
mod imp {
    use super::STOPPED;
    use std::sync::atomic::Ordering;

    pub struct Guard;

    impl Guard {
        pub fn install() -> Guard {
            STOPPED.store(false, Ordering::SeqCst);
            Guard
        }
    }
}

pub use imp::Guard;
