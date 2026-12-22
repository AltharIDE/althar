//! Unsent page crops (the renderer's `shared/composer/draftCrops.ts`): they belong to the window's profile, alongside its
//! draft facts. Each capture has its own key so replacing or removing one never changes a crop another comment is
//! waiting to send.
//!
//! The renderer keeps them in IndexedDB (`althar.draft-crops`); here the host does, as the shell decides, through
//! [`Crops`]: [`DiskCrops`], files in the window folder. [`MemoryCrops`] keeps them for as long as the window runs: a
//! test's, and a window's with no folder.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::thread;

use futures_lite::future::{BoxedLocal, FutureExt};
use serde::{Deserialize, Serialize};

use crate::shared::items::images::{PictureType, ReadImage};
use crate::state::Saved;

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

/// Where a window's crops are kept, as its saved state says: the disk, once [`keep_in`] has said a folder.
#[derive(Clone)]
struct Kept(Rc<dyn Crops>);

/// Keeps the window's crops in `folder`, from before a composer first asks for one.
pub fn keep_in(saved: &Saved, folder: &Path) {
    saved.once(|| Kept(DiskCrops::new(folder.join(FOLDER))));
}

/// The window's crops: in its folder, or for as long as it runs where it was given none.
pub(crate) fn kept(saved: &Saved) -> Rc<dyn Crops> {
    saved.once(|| Kept(MemoryCrops::new())).0
}

/// The crops' folder, in the window's.
const FOLDER: &str = "draft-crops";

/// A crop as its file has it: what it is drawn from is made again as it is read.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredCrop {
    name: String,
    media_type: PictureType,
    data: String,
    digest: String,
    bytes: usize,
    width: Option<f64>,
    height: Option<f64>,
}

impl StoredCrop {
    fn of(crop: &ReadImage) -> StoredCrop {
        StoredCrop {
            name: crop.name.clone(),
            media_type: crop.media_type,
            data: crop.data.clone(),
            digest: crop.digest.clone(),
            bytes: crop.bytes,
            width: crop.width,
            height: crop.height,
        }
    }

    fn read(self) -> ReadImage {
        ReadImage {
            src: format!("data:{};base64,{}", self.media_type.as_str(), self.data),
            name: self.name,
            media_type: self.media_type,
            data: self.data,
            digest: self.digest,
            bytes: self.bytes,
            width: self.width,
            height: self.height,
        }
    }
}

type Work = Box<dyn FnOnce(&Path) + Send>;

/// Crops kept as files, one each, read and written in the order asked on a thread of their own, off the one that draws.
pub struct DiskCrops {
    works: async_channel::Sender<Work>,
}

impl DiskCrops {
    pub fn new(folder: PathBuf) -> Rc<DiskCrops> {
        let (works, asked) = async_channel::unbounded::<Work>();
        // With no thread to be had nothing is kept, and each ask is answered so.
        let _ = thread::Builder::new()
            .name("draft-crops".into())
            .spawn(move || {
                while let Ok(work) = asked.recv_blocking() {
                    work(&folder);
                }
            });
        Rc::new(DiskCrops { works })
    }

    /// Does `work` in the folder after what was asked before; none where nothing does it.
    fn after<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Path) -> T + Send + 'static,
    ) -> BoxedLocal<Option<T>> {
        let (done, waited) = async_channel::bounded(1);
        let asked = self.works.try_send(Box::new(move |folder| {
            let _ = done.send_blocking(work(folder));
        }));
        async move {
            asked.ok()?;
            waited.recv().await.ok()
        }
        .boxed_local()
    }
}

/// A crop's file, by its id; none for one that couldn't be a file's name.
fn file_of(folder: &Path, id: &str) -> Option<PathBuf> {
    let named = !id.is_empty()
        && (id.chars()).all(|one| one.is_ascii_alphanumeric() || one == '-' || one == '_');
    named.then(|| folder.join(format!("{id}.json")))
}

/// Writes it whole: to a file beside it, then moved over it.
fn put(folder: &Path, id: &str, crop: &StoredCrop) -> io::Result<()> {
    let path = file_of(folder, id).ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    let beside = path.with_extension("json.writing");
    fs::write(&beside, serde_json::to_vec(crop).map_err(io::Error::other)?)?;
    fs::rename(&beside, path)
}

impl Crops for DiskCrops {
    fn read(&self, id: &str) -> BoxedLocal<Option<ReadImage>> {
        let id = id.to_owned();
        let read = self.after(move |folder| {
            let bytes = fs::read(file_of(folder, &id)?).ok()?;
            serde_json::from_slice::<StoredCrop>(&bytes).ok()
        });
        async move { Some(read.await??.read()) }.boxed_local()
    }

    fn write(&self, id: &str, crop: &ReadImage) -> BoxedLocal<bool> {
        let (id, crop) = (id.to_owned(), StoredCrop::of(crop));
        let written = self.after(move |folder| put(folder, &id, &crop).is_ok());
        async move { written.await == Some(true) }.boxed_local()
    }

    fn remove(&self, id: &str) -> BoxedLocal<()> {
        let id = id.to_owned();
        let removed = self.after(move |folder| {
            if let Some(path) = file_of(folder, &id) {
                let _ = fs::remove_file(path);
            }
        });
        async move {
            removed.await;
        }
        .boxed_local()
    }
}

#[cfg(test)]
mod tests {
    use futures_lite::future::block_on;

    use super::*;

    fn crop() -> ReadImage {
        ReadImage {
            name: "comment-1.png".into(),
            media_type: PictureType::Png,
            data: "aGVsbG8=".into(),
            digest: "2cf24d".into(),
            bytes: 5,
            width: Some(120.0),
            height: None,
            src: "data:image/png;base64,aGVsbG8=".into(),
        }
    }

    #[test]
    fn a_crop_kept_on_the_disk_is_there_for_the_next_launch_until_it_is_removed() {
        let folder = std::env::temp_dir().join(format!("althar-crops-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let first = DiskCrops::new(folder.clone());
        assert!(block_on(first.write("crop-1", &crop())));
        // A name that would lead out of the folder keeps nothing.
        assert!(!block_on(first.write("../crop", &crop())));
        let next = DiskCrops::new(folder.clone());
        assert_eq!(block_on(next.read("crop-1")), Some(crop()));
        assert_eq!(block_on(next.read("crop-2")), None);
        block_on(next.remove("crop-1"));
        assert_eq!(block_on(next.read("crop-1")), None);
        let _ = fs::remove_dir_all(&folder);
    }
}
