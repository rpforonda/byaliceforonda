//! Which answer a page still waits for. Answers can arrive in any order, also after the page moved
//! on, so each request gets a number and only the number the page waits for counts. Plain Rust, so
//! it can be tested without a browser.

/// Numbers requests of one kind, of which only the newest counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Newest(u32);

impl Newest {
    /// Starts a request that replaces the earlier ones.
    pub fn begin(&mut self) -> u32 {
        self.0 += 1;
        self.0
    }

    /// Whether `request` is still the newest.
    pub fn is(self, request: u32) -> bool {
        self.0 == request
    }
}

/// What the order status page waits for: loading an order, or one action (a lookup, an answer to a
/// proof, a message, a cancellation).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageRequests {
    newest: Newest,
    waiting: Waiting,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Waiting {
    #[default]
    Nothing,
    Load,
    Action,
}

impl PageRequests {
    /// Starts loading an order. It replaces whatever the page waited for, the same order included:
    /// an action's answer belongs to the page that is going away.
    pub fn begin_load(&mut self) -> u32 {
        self.waiting = Waiting::Load;
        self.newest.begin()
    }

    /// Starts an action, unless the page is waiting for something already.
    pub fn begin_action(&mut self) -> Option<u32> {
        if self.waiting != Waiting::Nothing {
            return None;
        }
        self.waiting = Waiting::Action;
        Some(self.newest.begin())
    }

    /// The whole answer to `request` is here, or it failed. `true` once, and only if the page still
    /// waits for it; otherwise the answer must change nothing.
    pub fn settle(&mut self, request: u32) -> bool {
        let awaited = self.waiting != Waiting::Nothing && self.newest.is(request);
        if awaited {
            self.waiting = Waiting::Nothing;
        }
        awaited
    }

    /// Whether an action is under way.
    pub fn is_acting(self) -> bool {
        self.waiting == Waiting::Action
    }
}

#[cfg(test)]
mod reviewer_requests {
    use super::*;

    #[test]
    fn same_token_reloads_accept_only_the_latest_answer_once() {
        let mut page = PageRequests::default();
        let first = page.begin_load();
        let second = page.begin_load();
        assert_ne!(first, second);
        assert!(page.begin_action().is_none());
        assert!(page.settle(second));
        assert!(!page.settle(first));
        assert!(!page.settle(second));
        assert!(page.begin_action().is_some());
    }

    #[test]
    fn return_to_first_order_does_not_revive_its_first_load() {
        let mut page = PageRequests::default();
        let a1 = page.begin_load();
        let b = page.begin_load();
        let a2 = page.begin_load();
        assert!(!page.settle(a1));
        assert!(!page.settle(b));
        assert!(page.begin_action().is_none());
        assert!(page.settle(a2));
        assert!(page.begin_action().is_some());
    }

    #[test]
    fn obsolete_action_cannot_settle_new_load_or_new_action() {
        let mut page = PageRequests::default();
        let loaded = page.begin_load();
        assert!(page.settle(loaded));
        let a = page.begin_action().unwrap();
        assert!(page.is_acting());
        assert!(page.begin_action().is_none());
        let load = page.begin_load();
        assert!(!page.is_acting());
        assert!(!page.settle(a));
        assert!(page.begin_action().is_none());
        assert!(page.settle(load));
        let b = page.begin_action().unwrap();
        assert!(!page.settle(a));
        assert!(!page.settle(loaded));
        assert!(page.is_acting());
        assert!(page.settle(b));
        assert!(!page.is_acting());
        assert!(!page.settle(b));
        assert!(page.begin_action().is_some());
    }

    #[test]
    fn newest_list_request_keeps_aba_filter_answers_separate() {
        let mut newest = Newest::default();
        let a1 = newest.begin();
        let b = newest.begin();
        let a2 = newest.begin();
        assert!(!newest.is(a1));
        assert!(!newest.is(b));
        assert!(newest.is(a2));
    }
}
