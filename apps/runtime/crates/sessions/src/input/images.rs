//! The images the person sends with a message (packages/runtime/src/sessions/input/sentImages.ts; docs/architecture/07):
//! read from the bytes the window sent, or from the store where Althar keeps one already, as when a message waiting its
//! turn is taken back and sent again. The bytes are believed, not a name: only PNG, JPEG, GIF and WebP are sent, each of at
//! most [`IMAGE_BYTES`], and a message carries at most [`MESSAGE_IMAGES`]. Each is written to the artifact store before the
//! command that records the message runs, so no file is written inside its transaction; the message names them by their
//! digests.

use althar_kit::errors::{ErrorCode, ImageRefusal};
use althar_kit::js::{slice_to, trim};
use althar_rt_store::artifacts::handed::{decoded, decoded_length};
use althar_rt_store::artifacts::{Artifacts, picture_size, picture_type};
use althar_rt_store::reads::{Lane, first};
use althar_rt_store::{ActError, Reads};

/// Images in one message.
pub const MESSAGE_IMAGES: usize = 10;
/// Bytes in one image, as sent.
pub const IMAGE_BYTES: usize = 5 * 1024 * 1024;
/// How much of a name is kept: a file's name, not a paragraph.
const NAME_KEPT: usize = 200;

/// What an image sent with a message is read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageSource {
    /// Its bytes, in base64.
    Data(String),
    /// One of the project's own pictures, by its digest.
    Digest(String),
}

/// An image sent with a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentImage {
    pub source: ImageSource,
    pub name: Option<String>,
}

/// An image the person sent, in the store, for its message to record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputImage {
    pub sha256: String,
    pub size: usize,
    pub media_type: &'static str,
    /// Its width and height, where its bytes say them.
    pub pixels: Option<(u32, u32)>,
    pub name: Option<String>,
}

fn refused(why: ImageRefusal, name: Option<&String>) -> ActError {
    // Each by its name, where its words name it.
    let named = matches!(
        why,
        ImageRefusal::Unsupported | ImageRefusal::TooLarge | ImageRefusal::Missing
    );
    let name = name.filter(|_| named).cloned();
    ErrorCode::ImageRefused { why, name }.into()
}

/// One image's bytes: from the window, or from the store, where it is one of the project's own pictures.
async fn bytes_of(
    reads: &Reads,
    artifacts: &Artifacts,
    project_id: &str,
    source: ImageSource,
    name: Option<&String>,
) -> Result<Vec<u8>, ActError> {
    let digest = match source {
        ImageSource::Data(data) => {
            if decoded_length(&data) > IMAGE_BYTES {
                return Err(refused(ImageRefusal::TooLarge, name));
            }
            return Ok(decoded(&data));
        }
        ImageSource::Digest(digest) => digest,
    };
    let (project, sha256) = (project_id.to_owned(), digest.clone());
    let known = reads.run(Lane::Interactive, move |connection| {
        first(
            connection,
            "SELECT id FROM artifacts WHERE project_id = ?1 AND sha256 = ?2 AND kind = 'image' LIMIT 1",
            [project, sha256],
            |row| row.get::<_, String>(0),
        )
    });
    let missing = || refused(ImageRefusal::Missing, name);
    known.await?.ok_or_else(missing)?;
    let artifacts = artifacts.clone();
    let read = tokio::task::spawn_blocking(move || artifacts.read(&digest)).await;
    read.ok().flatten().ok_or_else(missing)
}

/// Reads, checks and keeps the images sent with a message, in their order; refused whole where one can't be sent.
pub async fn keep_images(
    reads: &Reads,
    artifacts: &Artifacts,
    project_id: &str,
    images: Vec<SentImage>,
) -> Result<Vec<InputImage>, ActError> {
    if images.len() > MESSAGE_IMAGES {
        return Err(refused(ImageRefusal::TooMany, None));
    }
    let mut kept = Vec::with_capacity(images.len());
    for image in images {
        let name = image.name.as_deref().map(trim);
        let name = name.filter(|name| !name.is_empty());
        let name = name.map(|name| slice_to(name, NAME_KEPT));
        let bytes = bytes_of(reads, artifacts, project_id, image.source, name.as_ref()).await?;
        let Some(media_type) = picture_type(&bytes) else {
            return Err(refused(ImageRefusal::Unsupported, name.as_ref()));
        };
        if bytes.len() > IMAGE_BYTES {
            return Err(refused(ImageRefusal::TooLarge, name.as_ref()));
        }
        let pixels = picture_size(&bytes, media_type);
        let Some(put) = artifacts.put(bytes).await else {
            return Err(refused(ImageRefusal::Unkept, name.as_ref()));
        };
        kept.push(InputImage {
            sha256: put.sha256,
            size: put.size,
            media_type,
            pixels,
            name,
        });
    }
    Ok(kept)
}
