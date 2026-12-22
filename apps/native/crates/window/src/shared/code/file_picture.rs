//! A picture a markdown file names beside it (`![flow](docs/flow.png)`), read from where its thread's agent works (a task's
//! folder as it is now, the coordinator's default branch at the commit its documents are read at), and drawn in place of
//! the words that stand for it until it comes (and where it can't: a file that isn't a picture, one out of the task's
//! folder) (the renderer's `shared/code/FilePicture.tsx`).

use std::rc::Rc;

use althar_client::Workspace;
use althar_client::reads::{Again, Watch};
use althar_contract::{CodeText, Lane};

use super::finds::image_read;
use crate::model::Scope;

/// What stands in the markdown where a picture is named.
#[derive(Clone, Debug, PartialEq)]
pub enum Pictured {
    /// Its words, while it is read and where it can't be.
    Words(String),
    /// The picture, as a data address, as wide as the file says (`<img width="48">`), never past the page.
    Image {
        src: String,
        alt: String,
        title: Option<String>,
        width: Option<String>,
    },
}

/// The picture at `path` of a thread's place.
pub struct FilePicture {
    read: Watch<CodeText>,
    alt: String,
    title: Option<String>,
    width: Option<String>,
}

impl FilePicture {
    pub fn new(
        workspace: &Workspace,
        scope: &Scope,
        thread_id: &str,
        path: &str,
        alt: &str,
        title: Option<&str>,
        width: Option<&str>,
    ) -> FilePicture {
        let read = image_read(thread_id, path);
        let told = scope.clone();
        let watch = workspace.reads().watch(&read, true, move || told.changed());
        // A document opened again shows its pictures as they are now, as it shows its text.
        workspace
            .reads()
            .invalidate(&read.key, Again::Shown, Lane::Immediate);
        FilePicture {
            read: watch,
            alt: alt.to_owned(),
            title: title.map(str::to_owned),
            width: width.map(str::to_owned),
        }
    }

    /// What was read at its path; none yet, and where it can't be.
    pub fn read(&self) -> Option<Rc<CodeText>> {
        self.read.data()
    }

    /// The picture, or its words while it is read and where it can't be.
    pub fn shown(&self) -> Pictured {
        let data: Option<Rc<CodeText>> = self.read.data();
        match data.as_deref().and_then(|text| text.image.as_ref()) {
            None => Pictured::Words(self.alt.clone()),
            Some(image) => Pictured::Image {
                src: format!("data:{};base64,{}", image.r#type, image.data),
                alt: self.alt.clone(),
                title: self.title.clone(),
                width: self.width.clone(),
            },
        }
    }
}
