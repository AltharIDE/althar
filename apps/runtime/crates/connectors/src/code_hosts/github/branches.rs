//! Branches and commits on GitHub: where a branch is, what is in it, who made a commit, and what merging into one needs.

use std::sync::atomic::Ordering;

use super::answers::{Behind, User};
use super::queue_state::queue_key;
use super::rules::{
    Known, PullRulesAnswer, RulesetRule, Rulesets, merge_rules_of, merge_rules_query,
    names_newer_fields, rulesets_of,
};
use super::{GitHub, Heard, lock};
use crate::code_hosts::mentions::{Author, author_as_committed, bot_name};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{ChangeRequest, MergeRules, Person, Repository};
use crate::products::escapes::{branch_path, encode_component};
use crate::shape::shape;

/// How long whether a branch's classic protection requires it up to date is kept: an admin's setting, read once an hour.
const STRICT_KEPT_MS: i64 = 60 * 60_000;

shape! {
    struct BranchAnswer { commit: super::answers::ShaAnswer }

    struct ProtectionAnswer { protected?: bool }

    struct AuthorAnswer {
        name: String,
        email: String,
    }

    struct GitCommit { author?: Option<AuthorAnswer> }

    /// A commit as GitHub reads one: the account it links its author to, by the address, and its author as git names them.
    struct CommitAnswer {
        author?: Option<User>,
        commit: GitCommit,
    }

    struct RequiredChecksAnswer { strict?: bool }
}

althar_kit::js::patterns! {
    /// The address GitHub gives an app's commits: `41898282+github-actions[bot]@users.noreply.github.com`.
    APP_ADDRESS = any_case(r"\[bot\]@users\.noreply\.");
    /// What GitHub says to an admin of a branch with no required checks.
    NOT_PROTECTED = any_case(r"not enabled|not protected");
}

impl GitHub {
    /// How far `later` is behind `earlier`, each a commit or a branch, as a path.
    fn compared(&self, repository: &Repository, earlier: &str, later: &str) -> String {
        let at = self.repo(&repository.path);
        format!("{at}/compare/{earlier}...{later}")
    }

    /// Whether `later` is `earlier` or comes after it, each as a path: `compare` counts what `earlier` has that `later`
    /// hasn't.
    async fn after(
        &self,
        repository: &Repository,
        earlier: &str,
        later: &str,
    ) -> Result<bool, ConnectorFailed> {
        let at = self.compared(repository, earlier, later);
        let compared: Behind = self.http.get(&at).await?;
        Ok(compared.behind_by == Num(0.0))
    }

    pub(super) async fn branch_head(
        &self,
        repository: &Repository,
        branch: &str,
    ) -> Result<String, ConnectorFailed> {
        let at = self.repo(&repository.path);
        let at = format!("{at}/branches/{}", branch_path(branch));
        let answer: BranchAnswer = self.http.get(&at).await?;
        Ok(answer.commit.sha)
    }

    pub(super) async fn is_protected(
        &self,
        repository: &Repository,
        branch: &str,
    ) -> Result<bool, ConnectorFailed> {
        let at = self.repo(&repository.path);
        let at = format!("{at}/branches/{}", branch_path(branch));
        let answer: ProtectionAnswer = self.http.get(&at).await?;
        Ok(answer.protected == Some(true))
    }

    /// Behind by nothing: every commit of `sha` is in the branch already.
    pub(super) async fn contains(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        sha: &str,
    ) -> Result<bool, ConnectorFailed> {
        let Some(head) = &change.head_sha else {
            return Ok(false);
        };
        let (sha, head) = (encode_component(sha), encode_component(head));
        self.after(repository, &sha, &head).await
    }

    /// By the account GitHub links its author's address to; an address it links none to is an app's where it is one's.
    pub(super) async fn made_by(
        &self,
        repository: &Repository,
        sha: &str,
    ) -> Result<Option<Person>, ConnectorFailed> {
        let at = self.repo(&repository.path);
        let at = format!("{at}/commits/{}", encode_component(sha));
        let made: CommitAnswer = self.http.get(&at).await?;
        if let Some(author) = made.author.flatten() {
            return Ok(Some(author.person()));
        }
        Ok(made.commit.author.flatten().map(|author| {
            let AuthorAnswer { name, email } = author;
            let bot = bot_name(&name) || APP_ADDRESS.test(&email);
            author_as_committed(Author { name, email }, bot)
        }))
    }

    /// Whether a change's head is the merge GitHub's update-branch made from `from`: two parents, the first of them `from`,
    /// the second `base` where given.
    pub(super) async fn made_from(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        from: &str,
        base: Option<&str>,
    ) -> Result<bool, ConnectorFailed> {
        let Some(head) = &change.head_sha else {
            return Ok(false);
        };
        let parents = self.parents_of(repository, head).await?;
        let [first, merged] = parents.as_slice() else {
            return Ok(false);
        };
        if first != from {
            return Ok(false);
        }
        let Some(base) = base.filter(|base| merged != base) else {
            return Ok(true);
        };
        // The target moved on before GitHub merged it in the background: it merged the target's newer head, which comes
        // after the one asked for and is on the target still. A merge of another branch is neither.
        let (base, merged) = (encode_component(base), encode_component(merged));
        Ok(self.after(repository, &base, &merged).await?
            && self
                .after(repository, &merged, &branch_path(&change.target))
                .await?)
    }

    /// Whether a branch's classic protection requires it up to date before a merge: only an admin may read it, so for anyone
    /// else it is none, unknown. Kept an hour per branch, so it costs one call an hour, whoever reads it.
    async fn strict_of(&self, repository: &Repository, target: &str) -> Option<bool> {
        let key = queue_key(repository, target);
        let now = self.http.now();
        let known = lock(&self.stricts).get(&key).copied();
        if let Some(strict) = known.and_then(|known| known.within(now, STRICT_KEPT_MS)) {
            return strict;
        }
        let at = format!(
            "{}/branches/{}/protection/required_status_checks",
            self.repo(&repository.path),
            branch_path(target)
        );
        let (strict, kept) = match self.http.get::<RequiredChecksAnswer>(&at).await {
            Ok(checks) => (checks.strict, true),
            // To an admin, a branch with no required checks says so; to anyone else, GitHub says only Not Found, or
            // Forbidden: either is kept. A failure on the way (limited, unreachable, a server's error) isn't, so the next
            // read asks again.
            Err(refused) => {
                let none = refused.status == Some(404) && NOT_PROTECTED.test(&refused.message);
                let kept = matches!(refused.reason, Reason::NotFound | Reason::Forbidden);
                (none.then_some(false), kept)
            }
        };
        if kept {
            let heard = Heard {
                at: now,
                said: strict,
            };
            lock(&self.stricts).insert(key, heard);
        }
        strict
    }

    /// What GitHub says of a pull request's merge requirements. An Enterprise Server too old to know the newer fields is
    /// asked without them from then on.
    async fn pull_rules(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<PullRulesAnswer, ConnectorFailed> {
        let ask = |full: bool| async move {
            let named = Self::named(repository, change);
            let query = merge_rules_query(full);
            self.http.graphql(&self.graphql, &query, named).await
        };
        if !self.reads_rule.load(Ordering::Relaxed) {
            return ask(false).await;
        }
        match ask(true).await {
            Err(refused)
                if refused.reason == Reason::Rejected && names_newer_fields(&refused.message) =>
            {
                self.reads_rule.store(false, Ordering::Relaxed);
                ask(false).await
            }
            answered => answered,
        }
    }

    /// Its branch's rulesets, by ETag: one a server has none of, or won't say, adds nothing; GitHub's BLOCKED still shows.
    async fn rulesets(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<Rulesets, ConnectorFailed> {
        let at = self.repo(&repository.path);
        let at = format!("{at}/rules/branches/{}", branch_path(&change.target));
        match self.http.cached::<Vec<RulesetRule>>(&at).await {
            Ok(rules) => Ok(rulesets_of(&rules)),
            Err(refused)
                if matches!(
                    refused.reason,
                    Reason::NotFound | Reason::Forbidden | Reason::Rejected
                ) =>
            {
                Ok(Rulesets::default())
            }
            Err(refused) => Err(refused),
        }
    }

    /// What merging needs, as the model says.
    pub(super) async fn merge_rules(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<MergeRules, ConnectorFailed> {
        let (answer, rulesets) = tokio::try_join!(
            self.pull_rules(repository, change),
            self.rulesets(repository, change)
        )?;
        let pull = answer.repository.and_then(|repository| repository.pull);
        let pull = pull.ok_or_else(|| Self::no_pull(repository, change))?;
        // Required up to date where its rulesets or GitHub say; else as classic protection says, which only an admin reads,
        // and where there are no required checks, or no protection, it needs nothing.
        let said = rulesets.strict || pull.merge_state == "BEHIND";
        let nothing_needed =
            || self.reads_rule.load(Ordering::Relaxed) && !pull.has_required_checks();
        let classic = if said || nothing_needed() {
            Some(false)
        } else {
            self.strict_of(repository, &change.target).await
        };
        let strict = said || classic != Some(false);
        let head = change.head_sha.as_ref().filter(|_| strict);
        let behind = match head {
            None => None,
            Some(head) => {
                let (target, head) = (branch_path(&change.target), encode_component(head));
                let at = self.compared(repository, &target, &head);
                let compared = self.http.cached::<Behind>(&at).await;
                compared.ok().map(|compared| compared.behind_by)
            }
        };
        Ok(merge_rules_of(&Known {
            pull: &pull,
            rulesets: &rulesets,
            behind,
            strict: classic,
            merges: &repository.merges,
        }))
    }

    /// The commit a branch, a tag or a commit is at.
    pub(super) async fn commit_of(
        &self,
        repository: &Repository,
        reference: &str,
    ) -> Result<String, ConnectorFailed> {
        let at = self.repo(&repository.path);
        let at = format!("{at}/commits/{}", encode_component(reference));
        let commit: super::answers::ShaAnswer = self.http.get(&at).await?;
        Ok(commit.sha)
    }
}
