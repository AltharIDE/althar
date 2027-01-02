//! Products and services, and who is on them.

use serde::{Deserialize, Serialize};

/// Words a value is one of, each as JSON has it, in the TypeScript's order.
macro_rules! words {
    ($($(#[$about:meta])* $name:ident { $($(#[$one_about:meta])* $one:ident = $text:literal,)* })*) => {
        $($(#[$about])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
        pub enum $name {
            $($(#[$one_about])* #[serde(rename = $text)] $one,)*
        }

        impl $name {
            /// Every one, in the model's order.
            pub const ALL: &[Self] = &[$(Self::$one),*];

            /// It as JSON has it.
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$one => $text,)* }
            }

            /// The one a text says, where it says one.
            pub fn from_text(text: &str) -> Option<Self> {
                match text { $($text => Some(Self::$one),)* _ => None }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        })*
    };
}
pub(crate) use words;

words! {
    /// Every product Althar has, or will have, an adapter for. Cloud and Data Center are separate products.
    Product {
        /// GitHub, and GitHub Enterprise Server.
        GitHub = "github",
        /// GitLab, theirs or a company's own.
        GitLab = "gitlab",
        /// Bitbucket Cloud.
        BitbucketCloud = "bitbucket_cloud",
        /// Bitbucket Data Center.
        BitbucketDataCenter = "bitbucket_dc",
        /// Linear.
        Linear = "linear",
        /// Jira Cloud.
        JiraCloud = "jira_cloud",
        /// Jira Data Center.
        JiraDataCenter = "jira_dc",
        /// Trello.
        Trello = "trello",
        /// ClickUp.
        ClickUp = "clickup",
    }

    /// A service as a person connects it: a product's Cloud and Data Center editions are one service.
    Service {
        /// GitHub.
        GitHub = "github",
        /// GitLab.
        GitLab = "gitlab",
        /// Bitbucket.
        Bitbucket = "bitbucket",
        /// Linear.
        Linear = "linear",
        /// Jira.
        Jira = "jira",
        /// Trello.
        Trello = "trello",
        /// ClickUp.
        ClickUp = "clickup",
    }
}

/// Someone on the service: a person, or a bot such as CI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    /// The service's own id for them.
    pub id: String,
    /// The name they go by there.
    pub login: String,
    /// Their own name.
    pub name: Option<String>,
    /// Whether they are a bot.
    pub bot: bool,
}

/// The one part of a service a sign-in reaches, where it reaches only one (ADR-059): a Linear workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    /// What its links carry (`linear.app/<key>/issue/…`).
    pub key: String,
    /// What the person calls it.
    pub name: String,
}

/// Who a connection signs in as, and in which workspace, where a sign-in reaches only one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// The service's own id for them.
    pub id: String,
    /// The name they go by there.
    pub login: String,
    /// Their own name.
    pub name: Option<String>,
    /// The workspace the sign-in reaches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<Workspace>,
}
