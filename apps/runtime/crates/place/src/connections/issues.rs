//! Someone's issues for a project, from every tracker it draws on: the one it is bound to, and its own repository's; bound
//! to none, every tracker connected.

use althar_connectors::model::{Issue, Mine, Product};
use althar_connectors::trackers::tracker_capabilities;
use althar_rt_store::ReadError;
use futures_util::future::join_all;

use super::{Connections, HostOf, Resolved, Tracking};

/// How many are listed.
const LISTED: usize = 50;

impl Connections {
    /// The repository a project's tasks change, as its host has it, through a ready connection: where `#12` lives.
    pub async fn project_repository(
        &self,
        project_id: &str,
    ) -> Result<Option<Resolved>, ReadError> {
        let id = project_id.to_owned();
        let remotes = self.read(move |connection| {
            let mut statement = connection.prepare_cached(
                "SELECT remote_fingerprints AS remotes FROM repository_bindings WHERE project_id = ?1 AND detached_at IS NULL ORDER BY created_at LIMIT 1",
            )?;
            let mut rows = statement.query_map([id], |row| row.get::<_, String>(0))?;
            Ok(rows.next().transpose()?)
        });
        let Some(remotes) = remotes.await? else {
            return Ok(None);
        };
        let remotes: Vec<String> = serde_json::from_str(&remotes)
            .map_err(|error| ReadError::unreadable("a repository’s remotes", error))?;
        self.host_of(&remotes, HostOf::default()).await
    }

    /// The issues that are the person's, newest first, each with its tracker's product. A project bound to a tracker lists
    /// its issues there alone, beside its own repository's; `bound` is that tracker's connection.
    pub async fn my_issues(
        &self,
        project_id: &str,
        bound: Option<&str>,
    ) -> Result<Vec<(Product, Issue)>, ReadError> {
        let host = self.project_repository(project_id).await?;
        let its = |id: &str| host.as_ref().filter(|host| host.connection_id == id);
        let mut trackers = self.trackers().await?;
        trackers.retain(|one| {
            let id = one.connection_id.as_str();
            bound.is_none_or(|bound| bound == id) || its(id).is_some()
        });
        let listing = trackers.iter().map(|one| async {
            let Tracking {
                product, tracker, ..
            } = one;
            let mut which = Mine {
                container: None,
                limit: Some(LISTED),
            };
            // A code host's issues are listed for the project's own repository only.
            if tracker_capabilities(*product).is_some_and(|its| its.repositories) {
                let Some(host) = its(&one.connection_id) else {
                    return Vec::new();
                };
                which.container = Some(host.path.join("/"));
            }
            // One tracker that can't answer leaves the others' issues listed.
            let issues = tracker.mine(&which).await.unwrap_or_default();
            issues.into_iter().map(|issue| (*product, issue)).collect()
        });
        let mut listed: Vec<(Product, Issue)> = join_all(listing).await.concat();
        // Of two changed at once, the one listed later comes first.
        listed.reverse();
        listed.sort_by(|(_, a), (_, b)| b.updated_at.cmp(&a.updated_at));
        listed.truncate(LISTED);
        Ok(listed)
    }
}
