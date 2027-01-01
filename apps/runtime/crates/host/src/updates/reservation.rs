//! The profile's database, reserved for an update (apps/host/src/updates/reservation.ts): while its marker stands, a store of
//! either runtime opens only for the host that holds its token.

use std::path::{Path, PathBuf};

use althar_kit::files::{existing_directory, read_private, remove_private};
use serde::{Deserialize, Serialize};

use super::store::{Installation, Transaction, is_identifier, write_json};
use crate::config::error::{Code, HostError, Hosted};

#[derive(Serialize, Deserialize)]
struct Reservation {
    format: u8,
    token: String,
    owner: String,
}

fn reserved() -> HostError {
    HostError::new(
        Code::UpdateRecoveryRequired,
        "The database update reservation is missing, invalid or belongs to another installation. Its contents will not be restored or opened automatically.",
    )
}

#[cfg(unix)]
fn is_alone(found: &std::fs::Metadata) -> bool {
    std::os::unix::fs::MetadataExt::nlink(found) == 1
}

#[cfg(not(unix))]
fn is_alone(_: &std::fs::Metadata) -> bool {
    true
}

impl Installation {
    fn marker(&self) -> PathBuf {
        Path::new(&self.config.profile).join("althar.sqlite.maintenance")
    }

    fn owner(&self) -> String {
        self.root.to_string_lossy().into_owned()
    }

    /// Whose update the database is reserved for; none where it isn't. One of another installation's is refused.
    fn reservation(&self) -> Hosted<Option<Reservation>> {
        let kept = read_private(&self.marker(), 4096).map_err(|_| reserved())?;
        let Some(kept) = kept else { return Ok(None) };
        let read = serde_json::from_slice::<Reservation>(&kept).ok();
        let whole = read.filter(|read| {
            read.format == 1 && is_identifier(&read.token) && read.owner == self.owner()
        });
        whole.map(Some).ok_or_else(reserved)
    }

    pub fn reserve(&self, transaction: &Transaction) -> Hosted<()> {
        let profile = existing_directory(Path::new(&self.config.profile))?;
        let database = std::fs::symlink_metadata(profile.join("althar.sqlite"))?;
        if !database.is_file() || !is_alone(&database) {
            let words = "Managed updates require the profile database to be a regular file without symbolic or hard links.";
            return Err(HostError::new(Code::UpdateFailed, words));
        }
        self.reservation()?;
        let reservation = Reservation {
            format: 1,
            token: transaction.id.clone(),
            owner: self.owner(),
        };
        write_json(&self.marker(), &reservation)
    }

    /// That the database is reserved for this very update.
    pub fn assert_reserved(&self, transaction: &Transaction) -> Hosted<()> {
        let reservation = self.reservation()?;
        let same = reservation.is_some_and(|reservation| reservation.token == transaction.id);
        same.then_some(()).ok_or_else(reserved)
    }

    /// What lets the store open while it is reserved; none where it isn't. Asked only once the program that asks is known to be
    /// the one the journal lets open it.
    pub fn permit(&self) -> Hosted<Option<String>> {
        let under_way = self.state.transaction.as_ref();
        match (self.reservation()?, under_way) {
            (None, None) => Ok(None),
            (None, Some(_)) => Err(reserved()),
            (Some(reservation), Some(under_way)) if reservation.token != under_way.id => {
                Err(reserved())
            }
            (Some(reservation), _) => Ok(Some(reservation.token)),
        }
    }

    /// Lets go of the database; of an update's own reservation alone, where it is said whose.
    pub fn release_database(&self, token: Option<&str>) -> Hosted<()> {
        let Some(reservation) = self.reservation()? else {
            return Ok(());
        };
        if token.is_some_and(|token| token != reservation.token) {
            return Err(reserved());
        }
        Ok(remove_private(&self.marker(), 4096)?)
    }
}
