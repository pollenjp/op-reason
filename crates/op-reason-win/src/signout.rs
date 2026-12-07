//! The sign-out at the end of a batch, on every way out (design `2026-12-06-batch-approval-design.md` §3.2): a guard
//! that closes the session when it is dropped, unless it was closed already. A panic unwinds through it too, so the
//! approval of the batch never outlives the batch's process because of an error in it. Portable, so that its tests run
//! on Linux; the Windows side gives it the call that closes the session (`whoami`, then `signout --all`).

/// Closes the session once: by [`SignOut::finish`], or when dropped (also while a panic unwinds).
pub struct SignOut<F: FnMut() -> String> {
    close: Option<F>,
}

impl<F: FnMut() -> String> SignOut<F> {
    /// Armed with `close` when the batch must close the session (`armed`); a call that leaves the sessions alone (the
    /// payload's `lock: skipped`) is not armed.
    pub fn new(armed: bool, close: F) -> Self {
        SignOut {
            close: armed.then_some(close),
        }
    }

    /// Closes the session now and returns the record's `signout` field (`skipped` when not armed).
    pub fn finish(&mut self) -> String {
        match self.close.take() {
            Some(mut close) => close(),
            None => "skipped".to_owned(),
        }
    }
}

impl<F: FnMut() -> String> Drop for SignOut<F> {
    fn drop(&mut self) {
        if let Some(mut close) = self.close.take() {
            let _ = close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    #[test]
    fn finish_closes_once() {
        let n = Cell::new(0);
        let mut g = SignOut::new(true, || {
            n.set(n.get() + 1);
            "ok".to_owned()
        });
        assert_eq!(g.finish(), "ok");
        assert_eq!(g.finish(), "skipped", "once only");
        drop(g);
        assert_eq!(n.get(), 1);
    }

    #[test]
    fn dropping_it_closes_the_session() {
        let n = Cell::new(0);
        {
            let _g = SignOut::new(true, || {
                n.set(n.get() + 1);
                "ok".to_owned()
            });
        }
        assert_eq!(n.get(), 1);
    }

    #[test]
    fn a_panic_closes_the_session() {
        let n = Cell::new(0);
        let r = catch_unwind(AssertUnwindSafe(|| {
            let _g = SignOut::new(true, || {
                n.set(n.get() + 1);
                "ok".to_owned()
            });
            panic!("a call of the batch went wrong");
        }));
        assert!(r.is_err());
        assert_eq!(n.get(), 1, "the session was closed while the panic unwound");
    }

    #[test]
    fn not_armed_leaves_the_sessions_alone() {
        let n = Cell::new(0);
        let mut g = SignOut::new(false, || {
            n.set(n.get() + 1);
            "ok".to_owned()
        });
        assert_eq!(g.finish(), "skipped");
        drop(g);
        assert_eq!(n.get(), 0);
    }
}
