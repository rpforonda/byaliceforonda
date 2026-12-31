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
