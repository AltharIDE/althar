//! What the app and the runtime say to each other outside the API, over the control channel: the messages Electron's
//! main and the runtime say over the utility process's parent port today, with the same shapes
//! (docs/plans/native/main.md, 1.2), but for `connect`, which a pipe can't carry a port for: the app says `open-window`
//! with the number it gave a connection on the pipe instead, and either end says `close-window` to end one
//! (apps/desktop/src/runtime/parent/pipeParent.ts).
//!
//! Each is typed here as far as the shell reads it. What only another part of the app reads, a page's call or a usage
//! event, stays JSON for that part to read.

use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Role;

/// A value that is never logged: a secret, or what one is sealed into.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Hidden(pub String);

impl fmt::Debug for Hidden {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Hidden(…)")
    }
}

/// An answer to an ask, where the shell answers one: its value, or why not.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The app's answer to a seal or an open: the sealed or opened value, or why not, with the marks that say why
/// (apps/desktop/src/runtime/sealing.ts): `keyring`, no keyring to seal with; `unreadable`, a key that is lost.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Sealed {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Hidden>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keyring: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unreadable: bool,
}

/// What only the shell tells the runtime, as it opens and closes connections and stops it: never the app's to say, so
/// no connection's number or a stop goes by the shell.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Said {
    /// Serve connection `c` on the pipe, as a window or as the app's own: in place of Electron's `connect`.
    OpenWindow { c: u32, role: Role },
    /// Connection `c` is over.
    CloseWindow { c: u32 },
    /// Stop every session, record it, and exit.
    Shutdown,
}

/// What the app tells the runtime ([`Runtime::post`](super::Runtime::post)).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum ToRuntime {
    /// The first window has drawn: the runtime's background work and its network calls wait for this.
    FirstScreen,
    Language {
        locale: String,
    },
    Online {
        online: bool,
    },
    /// The proxy the system's settings say now, for Node's own network (proxy.rs): each a URL, or none, and the hosts
    /// that go direct.
    Proxy {
        http: Option<String>,
        https: Option<String>,
        bypass: String,
    },
    /// Whether the meter is on, so the runtime reads the computer for its trace.
    Load {
        on: bool,
    },
    Accounts {
        on: bool,
    },
    /// Whether the command line's private socket is open.
    CommandLine {
        on: bool,
    },
    /// The folder the person chose for new tasks' folders, or the default again.
    TaskRoot {
        chosen: Option<String>,
    },
    /// A folder the person chose: the runtime answers with its grant (`folder-allowed`).
    AllowFolder {
        request_id: String,
        path: String,
    },
    /// What a report needs of the runtime, about a thread where one is named.
    Facts {
        request_id: String,
        thread_id: Option<String>,
    },
    Names {
        request_id: String,
    },
    Work {
        request_id: String,
    },
    OwnServers {
        request_id: String,
    },
    OwnSkills {
        request_id: String,
    },
    SettledAmong {
        request_id: String,
        owners: Vec<String>,
    },
    Sealed {
        request_id: String,
        #[serde(flatten)]
        sealed: Sealed,
    },
    ScreenshotTaken {
        request_id: String,
        #[serde(flatten)]
        answer: Answer,
    },
    PageDone {
        request_id: String,
        #[serde(flatten)]
        answer: Answer,
    },
    ComputerDone {
        request_id: String,
        #[serde(flatten)]
        answer: Answer,
    },
}

/// What the runtime tells the app.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum FromRuntime {
    /// How far its launch has come, for the windows to show.
    StartupStage {
        stage: String,
    },
    RuntimeReady,
    /// The ports Althar's runtime listens on, which no canvas may reach.
    Listening {
        ports: Vec<u16>,
    },
    /// The runtime ended connection `c`, or refused to open it.
    CloseWindow {
        c: u32,
    },
    /// A secret to seal with the system's keychain, or one to open: answered with `sealed`.
    Seal {
        request_id: String,
        value: Hidden,
    },
    Open {
        request_id: String,
        value: Hidden,
    },
    Screenshot {
        request_id: String,
        shot: Value,
    },
    Page {
        request_id: String,
        owner: Value,
        call: Value,
    },
    PageCancel {
        request_id: String,
    },
    Computer {
        id: String,
        owner: Value,
        call: Value,
    },
    ComputerCancel {
        id: String,
    },
    ComputerTurnEnded {
        owner: Value,
    },
    /// Tasks over and projects removed: what their pages kept goes.
    Settled {
        owners: Vec<String>,
    },
    SettledAmong {
        request_id: String,
        value: Vec<String>,
    },
    Facts {
        request_id: String,
        #[serde(flatten)]
        answer: Answer,
    },
    Names {
        request_id: String,
        #[serde(flatten)]
        answer: Answer,
    },
    Work {
        request_id: String,
        #[serde(flatten)]
        answer: Answer,
    },
    OwnServers {
        request_id: String,
        #[serde(flatten)]
        answer: Answer,
    },
    OwnSkills {
        request_id: String,
        #[serde(flatten)]
        answer: Answer,
    },
    FolderAllowed {
        request_id: String,
        grant: Option<String>,
    },
    Usage {
        usage: Value,
        usage_at: i64,
    },
    Crash {
        crash: Value,
    },
    /// An update couldn't move the store: the runtime serves nothing, and isn't started again.
    StoreFailed {
        stopped: String,
        backup: Option<String>,
        reason: String,
        /// Where the store is a newer Althar's (`newer`), the version that opened it last.
        #[serde(default)]
        version: Option<String>,
    },
    /// Another Althar, or the command line, has the profile open.
    ProfileInUse {
        reason: String,
    },
}

impl FromRuntime {
    /// A message as the runtime said it; where the shell doesn't know it, or can't read it, its type, for the log.
    pub fn read(message: Value) -> Result<FromRuntime, String> {
        let kind = message
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("(none)")
            .to_owned();
        serde_json::from_value(message).map_err(|_| kind)
    }

    /// Whether the runtime stopped on a store it can't serve: starting it again would say the same.
    pub fn stops_the_store(&self) -> bool {
        matches!(
            self,
            FromRuntime::StoreFailed { .. } | FromRuntime::ProfileInUse { .. }
        )
    }
}

impl ToRuntime {
    pub fn to_json(&self) -> Value {
        // Every member is a string, a number, a bool or JSON already: nothing here fails to serialize.
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// Whether it says how things stand, rather than asks or answers: the last of each kind is kept, and each runtime
    /// that starts hears it, as Electron's main tells each one it starts what it needs to know.
    pub fn is_state(&self) -> bool {
        matches!(
            self,
            ToRuntime::FirstScreen
                | ToRuntime::Language { .. }
                | ToRuntime::Online { .. }
                | ToRuntime::Proxy { .. }
                | ToRuntime::Load { .. }
                | ToRuntime::Accounts { .. }
                | ToRuntime::CommandLine { .. }
                | ToRuntime::TaskRoot { .. }
        )
    }

    /// Where it asks the runtime something, the request's id and what answers it.
    pub(crate) fn ask(&self) -> Option<(&str, Ask)> {
        Some(match self {
            ToRuntime::Facts { request_id, .. } => (request_id, Ask::Facts),
            ToRuntime::Names { request_id } => (request_id, Ask::Names),
            ToRuntime::Work { request_id } => (request_id, Ask::Work),
            ToRuntime::OwnServers { request_id } => (request_id, Ask::OwnServers),
            ToRuntime::OwnSkills { request_id } => (request_id, Ask::OwnSkills),
            ToRuntime::AllowFolder { request_id, .. } => (request_id, Ask::Folder),
            ToRuntime::SettledAmong { request_id, .. } => (request_id, Ask::SettledAmong),
            _ => return None,
        })
    }

    /// Its type, as the runtime reads it: for the log, which never says more of it.
    pub fn kind(&self) -> String {
        self.to_json()["type"]
            .as_str()
            .unwrap_or("(none)")
            .to_owned()
    }
}

/// What the app asked the runtime, by what answers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    Facts,
    Names,
    Work,
    OwnServers,
    OwnSkills,
    Folder,
    SettledAmong,
}

impl Ask {
    /// The answer to an ask the runtime went without answering, as Electron's main gives it: nothing (null) for facts,
    /// names, work and the person's own servers and skills, no grant for a folder, and none of the owners settled.
    pub(crate) fn gone(self, request_id: String) -> FromRuntime {
        let answer = Answer::default();
        match self {
            Ask::Facts => FromRuntime::Facts { request_id, answer },
            Ask::Names => FromRuntime::Names { request_id, answer },
            Ask::Work => FromRuntime::Work { request_id, answer },
            Ask::OwnServers => FromRuntime::OwnServers { request_id, answer },
            Ask::OwnSkills => FromRuntime::OwnSkills { request_id, answer },
            Ask::Folder => FromRuntime::FolderAllowed {
                request_id,
                grant: None,
            },
            Ask::SettledAmong => FromRuntime::SettledAmong {
                request_id,
                value: Vec::new(),
            },
        }
    }
}

impl FromRuntime {
    /// Where it answers an ask of the app's, the request's id.
    pub(crate) fn answers(&self) -> Option<&str> {
        match self {
            FromRuntime::Facts { request_id, .. }
            | FromRuntime::Names { request_id, .. }
            | FromRuntime::Work { request_id, .. }
            | FromRuntime::OwnServers { request_id, .. }
            | FromRuntime::OwnSkills { request_id, .. }
            | FromRuntime::FolderAllowed { request_id, .. }
            | FromRuntime::SettledAmong { request_id, .. } => Some(request_id),
            _ => None,
        }
    }
}

impl Said {
    pub(crate) fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn says_each_message_as_the_runtime_reads_it() {
        assert_eq!(
            Said::OpenWindow {
                c: 3,
                role: Role::Window
            }
            .to_json(),
            json!({ "type": "open-window", "c": 3, "role": "window" })
        );
        assert_eq!(
            Said::OpenWindow {
                c: 4,
                role: Role::Internal
            }
            .to_json(),
            json!({ "type": "open-window", "c": 4, "role": "internal" })
        );
        assert_eq!(
            Said::CloseWindow { c: 3 }.to_json(),
            json!({ "type": "close-window", "c": 3 })
        );
        assert_eq!(Said::Shutdown.to_json(), json!({ "type": "shutdown" }));
        let said = |message: ToRuntime| message.to_json();
        assert_eq!(
            said(ToRuntime::FirstScreen),
            json!({ "type": "first-screen" })
        );
        assert_eq!(
            said(ToRuntime::CommandLine { on: true }),
            json!({ "type": "command-line", "on": true })
        );
        assert_eq!(
            said(ToRuntime::TaskRoot { chosen: None }),
            json!({ "type": "task-root", "chosen": null })
        );
        assert_eq!(
            said(ToRuntime::Facts {
                request_id: "r".into(),
                thread_id: None
            }),
            json!({ "type": "facts", "requestId": "r", "threadId": null })
        );
        assert_eq!(
            said(ToRuntime::Sealed {
                request_id: "r".into(),
                sealed: Sealed {
                    error: Some("no".into()),
                    keyring: true,
                    ..Default::default()
                }
            }),
            json!({ "type": "sealed", "requestId": "r", "error": "no", "keyring": true })
        );
        assert_eq!(
            said(ToRuntime::PageDone {
                request_id: "r".into(),
                answer: Answer {
                    value: Some(json!({ "ok": 1 })),
                    error: None
                }
            }),
            json!({ "type": "page-done", "requestId": "r", "value": { "ok": 1 } })
        );
    }

    #[test]
    fn reads_what_the_runtime_says_and_names_what_it_doesnt_know() {
        assert_eq!(
            FromRuntime::read(json!({ "type": "startup-stage", "stage": "data" })),
            Ok(FromRuntime::StartupStage {
                stage: "data".into()
            })
        );
        assert_eq!(
            FromRuntime::read(json!({ "type": "close-window", "c": 2 })),
            Ok(FromRuntime::CloseWindow { c: 2 })
        );
        assert_eq!(
            FromRuntime::read(
                json!({ "type": "facts", "requestId": "r", "error": "The store isn’t open." })
            ),
            Ok(FromRuntime::Facts {
                request_id: "r".into(),
                answer: Answer {
                    value: None,
                    error: Some("The store isn’t open.".into())
                }
            })
        );
        assert_eq!(
            FromRuntime::read(json!({ "type": "usage", "usage": { "name": "x" }, "usageAt": 17 })),
            Ok(FromRuntime::Usage {
                usage: json!({ "name": "x" }),
                usage_at: 17
            })
        );
        assert!(FromRuntime::read(json!({ "type": "store-failed", "stopped": "moving", "backup": null, "reason": "r" })).unwrap().stops_the_store());
        assert_eq!(
            FromRuntime::read(json!({ "type": "something-new", "at": 1 })),
            Err("something-new".into())
        );
        assert_eq!(
            FromRuntime::read(json!({ "type": "seal" })),
            Err("seal".into())
        );
    }

    #[test]
    fn keeps_what_says_how_things_stand_and_answers_an_ask_gone_as_electrons_main_does() {
        assert!(ToRuntime::FirstScreen.is_state());
        assert!(ToRuntime::TaskRoot { chosen: None }.is_state());
        assert!(
            !ToRuntime::Names {
                request_id: "r".into()
            }
            .is_state()
        );
        let asked = ToRuntime::SettledAmong {
            request_id: "s".into(),
            owners: vec!["task".into()],
        };
        assert_eq!(asked.ask(), Some(("s", Ask::SettledAmong)));
        assert_eq!(asked.kind(), "settled-among");
        assert_eq!(ToRuntime::FirstScreen.ask(), None);
        let gone = |ask: Ask| {
            let answer = ask.gone("r".into());
            assert_eq!(answer.answers(), Some("r"));
            answer
        };
        assert_eq!(
            gone(Ask::Work),
            FromRuntime::Work {
                request_id: "r".into(),
                answer: Answer::default()
            }
        );
        assert_eq!(
            gone(Ask::Folder),
            FromRuntime::FolderAllowed {
                request_id: "r".into(),
                grant: None
            }
        );
        assert_eq!(
            gone(Ask::SettledAmong),
            FromRuntime::SettledAmong {
                request_id: "r".into(),
                value: vec![]
            }
        );
    }

    #[test]
    fn never_shows_a_secret_in_a_log() {
        let asked =
            FromRuntime::read(json!({ "type": "seal", "requestId": "r", "value": "the token" }))
                .unwrap();
        assert!(!format!("{asked:?}").contains("the token"));
        let told = ToRuntime::Sealed {
            request_id: "r".into(),
            sealed: Sealed {
                value: Some(Hidden("f00d".into())),
                ..Default::default()
            },
        };
        assert!(!format!("{told:?}").contains("f00d"));
        assert_eq!(told.to_json()["value"], "f00d");
    }
}
