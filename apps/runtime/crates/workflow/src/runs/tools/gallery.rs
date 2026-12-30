//! The task's visual collection, as its lead reads it (`read_gallery`; packages/runtime/src/workflow/runs/evidenceGallery.ts).

use althar_record::json::Json;
use althar_rt_read::thread::gallery::keep;
use althar_rt_store::ActError;
use althar_tools::access::Access;

use super::Tools;

impl Tools {
    /// `read_gallery`: the collection as it stands, kept as it is read, so an edit names the revision its lead saw.
    pub(super) async fn read_gallery(self, access: Access, _: Json) -> Result<String, ActError> {
        let read = self.write(move |writing| Ok(keep(writing, &access.thread_id)?.said()));
        read.await
    }
}
