//! What is installed, as installs.json keeps it.

use althar_kit::js::by_language;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use super::{is_hex, is_tree_hash};
use crate::errors::StoreFailed;

/// Where an install came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// It can be refreshed from its repository.
    Github,
    /// Only importing it again refreshes it.
    Local,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Local => "local",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Review {
    NotReviewed,
    Reviewed,
}

impl Review {
    pub fn name(self) -> &'static str {
        match self {
            Self::NotReviewed => "not-reviewed",
            Self::Reviewed => "reviewed",
        }
    }
}

/// A field that is left out where there is none, and never null.
fn there<'de, D: Deserializer<'de>, T: Deserialize<'de>>(field: D) -> Result<Option<T>, D::Error> {
    T::deserialize(field).map(Some)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Install {
    pub id: String,
    pub source: Source,
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub repo: Option<String>,
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub sha: Option<String>,
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub subpath: Option<String>,
    /// The branch, tag or commit the person installed from, resolved again only when they check for updates.
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub r#ref: Option<String>,
    pub tree_hash: String,
    pub review: Review,
    /// Whether it is bound for use; installed is not the same as active.
    pub active: bool,
    /// Versions it had before, newest last, so an update can be rolled back; their objects are kept.
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub history: Option<Vec<Past>>,
}

/// A version an install had before. It says where it was from, as one installed in place of another source's goes back to
/// that source; one without a source is from the same one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Past {
    pub tree_hash: String,
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub sha: Option<String>,
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub source: Option<Source>,
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub repo: Option<String>,
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub subpath: Option<String>,
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub r#ref: Option<String>,
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub review: Option<Review>,
}

/// One install as a listing reads it: whole, or broken on its own with what can be told of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Listed {
    Install(Install),
    Broken {
        id: String,
        problem: String,
        /// Its place in the file.
        at: usize,
    },
}

impl Install {
    /// Reads one: or why it isn't one.
    pub(super) fn read(value: Value) -> Result<Self, String> {
        let install: Self = serde_json::from_value(value).map_err(|error| error.to_string())?;
        install.checked()?;
        Ok(install)
    }

    fn checked(&self) -> Result<(), String> {
        let past = self.history.iter().flatten();
        let hashes = past.clone().map(|past| &past.tree_hash);
        let commits = past.filter_map(|past| past.sha.as_ref()).chain(&self.sha);
        if self.id.is_empty() {
            return Err("an install has an id".to_owned());
        }
        if !hashes
            .chain([&self.tree_hash])
            .all(|hash| is_tree_hash(hash))
        {
            return Err("a tree hash is 64 lowercase hex characters".to_owned());
        }
        if !commits.into_iter().all(|sha| is_hex(sha, 40)) {
            return Err("a commit is 40 lowercase hex characters".to_owned());
        }
        if self.active && self.review == Review::NotReviewed {
            return Err("an install that was not reviewed cannot be active".to_owned());
        }
        Ok(())
    }
}

/// The installs of a file's value: a file that isn't an install list fails.
pub(super) fn listed_in(file: Value) -> Result<Vec<Value>, StoreFailed> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct File {
        version: Value,
        installs: Vec<Value>,
    }
    let why = match serde_json::from_value::<File>(file) {
        Ok(file) if file.version.as_f64() == Some(1.0) => return Ok(file.installs),
        Ok(_) => "its version isn't 1".to_owned(),
        Err(error) => error.to_string(),
    };
    Err(StoreFailed(format!("installs.json does not read: {why}")))
}

/// The file these installs make.
pub(super) fn written(installs: &[Install]) -> Result<String, StoreFailed> {
    #[derive(Serialize)]
    struct File<'a> {
        version: u8,
        installs: &'a [Install],
    }
    let not = |why: String| StoreFailed(format!("not an install list: {why}"));
    installs
        .iter()
        .try_for_each(Install::checked)
        .map_err(not)?;
    let file = File {
        version: 1,
        installs,
    };
    let text = serde_json::to_string_pretty(&file).map_err(|error| not(error.to_string()))?;
    Ok(format!("{text}\n"))
}

/// The installs with this one added, or in place of the one with its id. A replaced version's object stays.
pub(crate) fn in_order(mut installs: Vec<Install>, install: Install) -> Vec<Install> {
    installs.retain(|each| each.id != install.id);
    installs.push(install);
    installs.sort_by(|a, b| by_language(&a.id, &b.id));
    installs
}

/// An install's version and where it is from, as its history keeps it to roll back to.
pub(crate) fn version_of(install: &Install) -> Past {
    Past {
        tree_hash: install.tree_hash.clone(),
        sha: install.sha.clone(),
        source: Some(install.source),
        repo: install.repo.clone(),
        subpath: install.subpath.clone(),
        r#ref: install.r#ref.clone(),
        review: Some(install.review),
    }
}
