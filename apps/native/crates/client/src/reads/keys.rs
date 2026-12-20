//! The reads the window makes, each by its key (the renderer's `keys` and `reads(client)`, `data/reads.ts`): one
//! function a read, named as the renderer's key is, giving the [`Read`] a screen watches and the feed reads again.
//!
//! A key's name is the renderer's, so the feed's rules (which reads a change touches) read the same here.

use althar_contract::{AppSettings, GetInstructionsPayload, Instructions, NoPayload, calls};

use super::cache::{Read, ReadKey};

/// Althar's settings, as Settings shows them.
pub fn settings() -> Read<AppSettings> {
    Read::call::<calls::GetSettings>(ReadKey::new("settings"), NoPayload)
}

/// The person's instructions: every project's, then the project's where one is named.
pub fn instructions(project_id: Option<&str>) -> Read<Vec<Instructions>> {
    Read::call::<calls::GetInstructions>(
        ReadKey::new("instructions").of(project_id.map(str::to_owned)),
        GetInstructionsPayload {
            project_id: project_id.map(str::to_owned),
            ..Default::default()
        },
    )
}
