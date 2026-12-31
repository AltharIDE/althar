//! What Althar Cloud answers, and what is kept of it (packages/runtime/src/connections/cloudAccount.ts): each read as its shape
//! alone, and anything else in it left.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// A field that may be left out, or be null: which of the two is kept, as what is kept goes back as it came.
pub(super) type Maybe<T> = Option<Option<T>>;

fn said<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Started {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub expires_in: f64,
    pub interval: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: f64,
    #[serde(default, deserialize_with = "said")]
    pub session: Option<String>,
}

/// When an account is deleted, where that was asked for.
#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Deletion {
    pub due_at: String,
}

/// Who is signed in, as the cloud's `/me` says and as it is kept: the cloud's own fields, where it gave them.
#[derive(Clone, PartialEq, Deserialize, Serialize)]
pub(super) struct Me {
    /// The account's id: a session kept before ids were has none until it is read again.
    #[serde(
        default,
        deserialize_with = "said",
        skip_serializing_if = "Option::is_none"
    )]
    pub id: Option<String>,
    pub name: String,
    #[serde(
        default,
        deserialize_with = "said",
        skip_serializing_if = "Option::is_none"
    )]
    pub email: Maybe<String>,
    #[serde(
        default,
        deserialize_with = "said",
        skip_serializing_if = "Option::is_none"
    )]
    pub handle: Maybe<String>,
    /// The picture's id at the cloud, which serves it to anyone.
    #[serde(
        default,
        deserialize_with = "said",
        skip_serializing_if = "Option::is_none"
    )]
    pub avatar: Maybe<String>,
    #[serde(
        default,
        deserialize_with = "said",
        skip_serializing_if = "Option::is_none"
    )]
    pub deletion: Maybe<Deletion>,
}

impl Me {
    /// The same account, as far as is known: a session kept before ids were has none, and is taken for another.
    pub fn is_same_as(&self, other: &Me) -> bool {
        self.id.is_some() && self.id == other.id
    }
}

/// A session as it is kept: its tokens, when the access token ends, its id where the cloud gave one, and who it is. Nothing
/// prints it.
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Session {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: String,
    #[serde(
        default,
        deserialize_with = "said",
        skip_serializing_if = "Option::is_none"
    )]
    pub session_id: Option<String>,
    pub person: Me,
}

/// Why a sign-in ended without the person choosing to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum EndedWhy {
    Elsewhere,
    RanOut,
}

/// A sign-in that ended without the person choosing to, as it is kept.
#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Ended {
    pub why: EndedWhy,
    pub person: Me,
    pub at: String,
    pub aside: bool,
}

#[derive(Deserialize)]
pub(super) struct Methods {
    pub email: Option<String>,
    pub passkeys: Vec<Passkey>,
    pub providers: Vec<Provider>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Passkey {
    pub credential_id: String,
    pub name: String,
    pub created_at: String,
    #[serde(default)]
    pub last_used_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Provider {
    pub provider: String,
    pub linked_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Place {
    pub id: String,
    pub via: String,
    #[serde(default)]
    pub device: Option<String>,
    pub method: String,
    pub signed_in_at: String,
    pub last_seen_at: String,
    pub current: bool,
}

#[derive(Deserialize)]
pub(super) struct Avatar {
    pub avatar: String,
}

#[derive(Deserialize)]
pub(super) struct ConfirmOptions {
    pub url: String,
}

/// A body as one of these; none where it isn't one. Each is an object: a list of its fields in turn isn't it.
pub(super) fn read<T: DeserializeOwned>(body: &Value) -> Option<T> {
    body.is_object().then(|| T::deserialize(body).ok())?
}

/// A body as a list of them.
pub(super) fn read_all<T: DeserializeOwned>(body: &Value) -> Option<Vec<T>> {
    body.as_array()?.iter().map(read).collect()
}

/// What was kept, as one of these.
pub(super) fn read_kept<T: DeserializeOwned>(kept: &str) -> Option<T> {
    read(&serde_json::from_str(kept).ok()?)
}
