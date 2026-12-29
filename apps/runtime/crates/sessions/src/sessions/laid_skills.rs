//! The skills laid out for a session, in a folder of its own: thrown away with it, however it goes. Whoever holds them says
//! when (`away`); let go of without a word, as where a start is cut off, they are thrown away behind whoever let go.

use std::sync::Arc;

use althar_kit::background::{Background, Scope};

use super::Core;
use super::ports::{GivenSkills, Outfit};

/// They, or none.
pub(super) struct LaidSkills {
    given: Option<GivenSkills>,
    outfit: Arc<dyn Outfit>,
    background: Background,
    closing: Arc<Scope>,
}

impl LaidSkills {
    pub fn of(core: &Core, given: Option<GivenSkills>) -> Self {
        Self {
            given,
            outfit: core.outfit.clone(),
            background: core.background.clone(),
            closing: core.closing.clone(),
        }
    }

    pub fn given(&self) -> Option<&GivenSkills> {
        self.given.as_ref()
    }

    /// Throws them away, and waits until they are.
    pub async fn away(mut self) {
        // Kept here until it is done: cut off meanwhile, it is done behind.
        if let Some(given) = &self.given {
            self.outfit.skills_over(given).await;
        }
        self.given = None;
    }
}

impl Drop for LaidSkills {
    fn drop(&mut self) {
        let Some(given) = self.given.take() else {
            return;
        };
        // Outside a runtime nothing can be done of it any more: the next launch clears what is left.
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        let outfit = self.outfit.clone();
        let away = async move { outfit.skills_over(&given).await };
        self.background
            .fork("Sessions.skillsOver", &self.closing, away);
    }
}
