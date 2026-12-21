//! Unsent page crops (the renderer's `shared/composer/draftCrops.ts`): they belong to the window's profile, alongside its
//! draft facts. Each capture has its own key so replacing or removing one never changes a crop another comment is
//! waiting to send.
//!
//! The renderer keeps them in IndexedDB (`althar.draft-crops`); here the host does, as the shell decides, through
//! [`Crops`]. [`MemoryCrops`] is the window's own copy for as long as it runs, and a test's.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use futures_lite::future::{BoxedLocal, FutureExt};

use crate::shared::items::images::ReadImage;

/// Where unsent crops are kept, by id.
pub trait Crops {
    /// The crop kept under `id`, or none where it is gone.
    fn read(&self, id: &str) -> BoxedLocal<Option<ReadImage>>;
    /// Keeps a crop under `id`: whether it was kept.
    fn write(&self, id: &str, crop: &ReadImage) -> BoxedLocal<bool>;
    fn remove(&self, id: &str) -> BoxedLocal<()>;
}

/// Crops kept in memory only.
#[derive(Default)]
pub struct MemoryCrops {
    kept: RefCell<BTreeMap<String, ReadImage>>,
}

impl MemoryCrops {
    pub fn new() -> Rc<MemoryCrops> {
        Rc::default()
    }

    /// The ids kept.
    pub fn ids(&self) -> Vec<String> {
        self.kept.borrow().keys().cloned().collect()
    }
}

impl Crops for MemoryCrops {
    fn read(&self, id: &str) -> BoxedLocal<Option<ReadImage>> {
        let found = self.kept.borrow().get(id).cloned();
        async move { found }.boxed_local()
    }

    fn write(&self, id: &str, crop: &ReadImage) -> BoxedLocal<bool> {
        self.kept.borrow_mut().insert(id.to_owned(), crop.clone());
        async { true }.boxed_local()
    }

    fn remove(&self, id: &str) -> BoxedLocal<()> {
        self.kept.borrow_mut().remove(id);
        async {}.boxed_local()
    }
}
