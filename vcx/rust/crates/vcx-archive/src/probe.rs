//! Where a test may make the archive fail, or change a file under it: the steps between which an interruption must
//! lose nothing.

use crate::error::Result;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Step<'a> {
    /// A source's native files were listed.
    Discovered,
    Captured(&'a Path),
    Projecting,
    Verifying,
    Removing(&'a Path),
    Publishing(&'a Path),
    /// Before a file or a folder is synced to the disk.
    Syncing(&'a Path),
    /// The conversation is archived, and his history import about to be told.
    Notifying(&'a Path, &'a str),
    /// A stored blob is about to be inflated.
    Inflating,
    /// The archive's lock is about to be taken.
    Locking,
    /// Whether a process has a trace open is about to be asked.
    CheckingHandles(&'a Path),
    /// A trace is in the archive, its file not yet removed.
    Committed,
}

#[cfg(not(test))]
pub(crate) fn reach(_: Step<'_>) -> Result<()> {
    Ok(())
}

#[cfg(test)]
pub(crate) use hook::{on, reach};

#[cfg(test)]
mod hook {
    use super::{Result, Step};
    use std::cell::RefCell;

    type Hook = Box<dyn FnMut(Step<'_>) -> Result<()>>;

    thread_local! {
        static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    pub(crate) struct Armed;

    impl Drop for Armed {
        fn drop(&mut self) {
            HOOK.with_borrow_mut(|hook| *hook = None);
        }
    }

    /// Runs `hook` at each step of this thread until the returned guard is dropped.
    pub(crate) fn on(hook: impl FnMut(Step<'_>) -> Result<()> + 'static) -> Armed {
        HOOK.with_borrow_mut(|slot| *slot = Some(Box::new(hook)));
        Armed
    }

    pub(crate) fn reach(step: Step<'_>) -> Result<()> {
        HOOK.with_borrow_mut(|hook| hook.as_mut().map_or(Ok(()), |hook| hook(step)))
    }
}
