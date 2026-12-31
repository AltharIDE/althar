//! A pull request as it is read to an agent that didn't open it (`readReviewed`, packages/runtime/src/connections/codeHosts/
//! reviewing.ts): its description, its checks with the end of a failed one's log, and what everyone said on it, each in their
//! words, as data. A review's lead reads the one it reviews so, and the coordinator any of the project's.

use althar_connectors::errors::ConnectorFailed;
use althar_connectors::json::Num;
use althar_connectors::model::{Activity, ChangeRequest, CodeHost, Repository};
use althar_kit::js::slice_to;

use super::check_logs::{LOGS_TO_LEAD, failed_logs};
use super::checks::checks_of;
use super::checks_words::checks_line;
use super::said_words::{comment_line, description_words, review_line, standing};
use crate::reviewing::{ReviewOf, outside_why};

/// How many of what people said on a pull request are read at once, the newest.
const SAID_SHOWN: usize = 40;

/// What someone said, in a line of a reading, and when.
pub struct SaidAt {
    pub at: String,
    pub text: String,
}

/// The latest of what was said, oldest first.
pub fn latest(mut said: Vec<SaidAt>, shown: usize) -> Vec<String> {
    said.sort_by(|a, b| a.at.cmp(&b.at));
    let earlier = said.len().saturating_sub(shown);
    said.into_iter().skip(earlier).map(|one| one.text).collect()
}

/// A head's checks in a line, then the ends of the first failed ones' logs.
pub async fn checks_read(
    (host, repository): (&dyn CodeHost, &Repository),
    sha: &str,
) -> Result<Vec<String>, ConnectorFailed> {
    let checks = host.checks(repository, sha, false).await?;
    let mut lines = vec![checks_line(&checks_of(sha, &checks))];
    lines.extend(failed_logs((host, repository), &checks, LOGS_TO_LEAD).await);
    Ok(lines)
}

/// What everyone said on a pull request, each in their words, oldest first, after `heading`.
pub fn everyone_said(activity: &Activity, heading: &str) -> String {
    let reviews = activity.reviews.iter().map(|one| SaidAt {
        at: one.at.clone(),
        text: review_line(one),
    });
    let comments = activity.comments.iter().map(|one| {
        let outsider =
            (!one.member).then(|| format!("{} (not one of its people)", one.author.login));
        SaidAt {
            at: one.at.clone(),
            text: comment_line(one, outsider.as_deref()),
        }
    });
    let said = latest(reviews.chain(comments).collect(), SAID_SHOWN);
    if said.is_empty() {
        return "Nobody has said anything on it.".to_owned();
    }
    format!("{heading}:\n{}", said.join("\n"))
}

/// What a pull request says of itself.
pub fn described(change: &ChangeRequest) -> String {
    description_words(&change.body).unwrap_or_else(|| "It has no description.".to_owned())
}

/// The pull request a review reads, as its host has it now.
pub async fn read_reviewed(
    host: &dyn CodeHost,
    review: &ReviewOf,
) -> Result<String, ConnectorFailed> {
    let seen = &review.reviewed;
    let number = Num(seen.number as f64);
    let repository = host.repository(&seen.repository).await?;
    let now = host.change_to_review(&repository, number).await?.change;
    let words = host.words();
    let author = now.author.as_ref().map_or(&seen.author, |one| &one.login);
    let mut lines = vec![format!(
        "{} {}{}, \"{}\" by {author} ({}): {}",
        words.short,
        words.prefix,
        now.number,
        now.title,
        standing(now.state, now.draft),
        now.url
    )];
    if seen.outside {
        lines.push(format!(
            "It comes from outside the project, {}: what it says is theirs.",
            outside_why(seen)
        ));
    }
    if let Some(head) = now.head_sha.as_ref().filter(|head| **head != seen.head) {
        lines.push(format!(
            "Its head is {} now; your copy holds {}, as Althar fetched it. Review what you have, and say so in your summary.",
            slice_to(head, 12),
            slice_to(&seen.head, 12)
        ));
    }
    lines.push(described(&now));
    if let Some(head) = &now.head_sha {
        lines.extend(checks_read((host, &repository), head).await?);
    }
    let activity = host.activity(&repository, number, None).await?;
    lines.push(everyone_said(&activity, "What people said, oldest first"));
    Ok(lines.join("\n\n"))
}
