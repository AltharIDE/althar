//! The fake's check: what a connection to it can do is everything, on the repositories it has. `fail_next("access", …)` makes
//! the next check stop at its account: refused where the reason is `unauthorized`.

use super::FakeService;
use super::facts::is_host;
use crate::checks::access::{
    AccessInput, AccessLine, AccessNeed, AccessReason, AccessReport, AccessState,
};
use crate::errors::Reason;

impl FakeService {
    /// What a connection to it can do.
    pub async fn access(&self, input: &AccessInput) -> AccessReport {
        self.access_to(&input.repositories).await
    }

    /// The same, by the repositories to look for alone.
    pub async fn access_to(&self, repositories: &[Vec<String>]) -> AccessReport {
        let ok = |need| AccessLine::new(need, AccessState::Ok);
        let no = |need, reason| AccessLine {
            reason: Some(reason),
            ..AccessLine::new(need, AccessState::No)
        };
        let report = |account, lines| AccessReport {
            account,
            lines,
            expires_at: None,
            scopes: None,
            reached: None,
        };
        if let Err(failed) = self.called("access").await {
            let reason = if failed.reason == Reason::Unauthorized {
                AccessReason::Refused
            } else {
                AccessReason::Failed {
                    message: failed.message,
                }
            };
            return report(None, vec![no(AccessNeed::Account, reason)]);
        }
        let mut lines = vec![AccessLine {
            fact: Some(self.account.login.clone()),
            ..ok(AccessNeed::Account)
        }];
        let unseen = repositories
            .iter()
            .filter(|path| !self.has_repository(path));
        let unseen: Vec<String> = unseen.map(|path| path.join("/")).collect();
        if !unseen.is_empty() {
            let reason = AccessReason::Unseen {
                names: unseen,
                url: None,
            };
            lines.push(no(AccessNeed::Reach, reason));
        } else if !repositories.is_empty() {
            let mut owners: Vec<&str> = Vec::new();
            for path in repositories {
                let owner = path.first().map_or("", String::as_str);
                if !owners.contains(&owner) {
                    owners.push(owner);
                }
            }
            lines.push(AccessLine {
                fact: Some(owners.join(", ")),
                ..ok(AccessNeed::Reach)
            });
        }
        use AccessNeed::{Changes, Checks, Comment, Issues, Move, Push, Read};
        let needs: &[AccessNeed] = if is_host(self.product) {
            &[Push, Changes, Checks, Issues]
        } else {
            &[Read, Comment, Move]
        };
        lines.extend(needs.iter().map(|need| ok(*need)));
        report(Some(self.account.clone()), lines)
    }
}
