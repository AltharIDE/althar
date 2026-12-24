//! Reading a conversation's earlier pages, as the person scrolls back to its top.

use std::rc::Rc;

use althar_client::Workspace;
use althar_store::wire::CollectionKey;

/// Reading the thread's earlier pages as the person scrolls back to its top: one at a time, and none while one fails
/// until the person scrolls back again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Earlier {
    reading: bool,
    failed: Option<String>,
    /// The top was within a view as the person last scrolled.
    at_top: bool,
}

impl Earlier {
    /// The person scrolled, `at_top` within a view of the top: whether to read the next earlier page, as there is more
    /// and none is being read. One that failed is read again only once they come back to the top.
    pub fn scrolled(&mut self, at_top: bool, whole: bool) -> bool {
        let arrived = at_top && !self.at_top;
        self.at_top = at_top;
        at_top && !whole && !self.reading && (self.failed.is_none() || arrived)
    }

    pub fn begin(&mut self) {
        self.reading = true;
        self.failed = None;
    }

    /// The page is read, or failed with why.
    pub fn end(&mut self, failed: Option<String>) {
        self.reading = false;
        self.failed = failed;
    }

    pub fn reading(&self) -> bool {
        self.reading
    }

    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }
}

/// The next earlier page of a thread, read into the store: why it wasn't, where it failed.
pub fn older_page(
    workspace: &Rc<Workspace>,
    thread: &CollectionKey,
) -> impl Future<Output = Option<String>> + use<> {
    let older = workspace.synced().older(thread);
    async move {
        let refused = older.await.err()?;
        Some(refused.map(|refusal| refusal.name).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_one_page_at_a_time_while_the_top_shows_and_there_is_more() {
        let mut earlier = Earlier::default();
        assert!(!earlier.scrolled(false, false) && !earlier.scrolled(true, true));
        assert!(earlier.scrolled(true, false));
        earlier.begin();
        assert!(earlier.reading() && !earlier.scrolled(true, false));
        earlier.end(None);
        assert!(earlier.scrolled(true, false));
    }

    #[test]
    fn a_page_that_failed_is_read_again_once_the_person_comes_back_to_the_top() {
        let mut earlier = Earlier::default();
        assert!(earlier.scrolled(true, false));
        earlier.begin();
        earlier.end(Some("Not reached".to_owned()));
        assert_eq!(earlier.failed(), Some("Not reached"));
        assert!(!earlier.scrolled(true, false));
        assert!(!earlier.scrolled(false, false));
        assert!(earlier.scrolled(true, false));
        earlier.begin();
        assert_eq!(earlier.failed(), None);
    }
}
