//! A settled task's pull request that Althar stopped listening to while it was open, such as an abandoned task's left open: read
//! once a launch, so its card says how it stands on its host now, not how it stood (`readSettled`, packages/runtime/src/workflow/
//! changes/changes.ts).

use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;

use super::records::Link;
use super::turns::Listening;
use crate::failed::Failed;

fn left_open(connection: &Connection) -> Result<Vec<Link>, ReadError> {
    let columns = Link::COLUMNS;
    let left = format!(
        "SELECT {columns} FROM external_links l
            WHERE kind = 'change' AND listening = 0 AND connection_id IS NOT NULL AND state = 'open'
              AND EXISTS (SELECT 1 FROM tasks k WHERE k.id = l.task_id AND k.state IN ('done', 'abandoned'))
              AND project_id IN (SELECT id FROM projects WHERE archived_at IS NULL)"
    );
    rows(connection, &left, [], Link::from)
}

impl Listening {
    pub(super) async fn read_settled(&self) {
        let left = match self.read(left_open).await {
            Ok(left) => left,
            Err(error) => {
                tracing::warn!(%error, "Could not read settled pull requests");
                return;
            }
        };
        for link in left {
            let (task_id, reading) = (link.task_id.clone(), self.read_left(link));
            if let Err(error) = self.locks.with_lock(&task_id, reading).await {
                tracing::warn!(%error, "Could not read a settled task’s pull request");
            }
        }
    }

    async fn read_left(&self, link: Link) -> Result<(), Failed> {
        let on = self.reach(link).await?;
        let read = (on.host).change(&on.repository, on.seen.number(), false);
        self.seen_now(&on, &read.await?, None).await
    }
}
