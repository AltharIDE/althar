//! Where the window is: a place on a workspace, by its address as the renderer's router has it (hash history,
//! `router.tsx`), so a link, a notification or the edge that names a place today names the same one here. An address
//! names a place on the workspace the window shows; a place carries which workspace it is on, so the window can keep
//! screens of several at once.
//!
//! | Address | Place |
//! |---|---|
//! | `#/`, `#/?chat=<thread>` | Home, with a chat open in its middle |
//! | `#/new` | A new project |
//! | `#/projects/<id>`, `?room=talk|board|both|…&section=…&automation=…` | A project, on a room |
//! | `#/threads/<id>` | A task's conversation |
//! | `#/settings/<section>` | Althar's settings |
//! | `#/pages/<owner>` | A web page in a tab of its own |
//! | `#/althar` | Althar's own tab |

use althar_client::HERE;

/// A place in the window: where, on which workspace.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    /// The workspace it is on, by the id the app keeps it by.
    pub workspace: String,
    pub at: At,
}

/// Where on a workspace.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum At {
    Home {
        chat: Option<String>,
    },
    New,
    Project {
        project_id: String,
        search: ProjectSearch,
    },
    Thread {
        thread_id: String,
    },
    Settings {
        section: String,
        /// A computer opened out in Computers: the workspace, or a worker by its id.
        worker: Option<String>,
    },
    Page {
        owner: String,
    },
    Althar,
}

/// What a project opens on, where an address asks (`features/project/search.ts`): a room, of its settings a section,
/// and of its automations the one open, or `new`. What isn't one of these is left out, as the renderer leaves it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ProjectSearch {
    pub room: Option<String>,
    pub section: Option<String>,
    pub automation: Option<String>,
}

/// The rooms a project opens on (the kit's `Room`).
pub(crate) const ROOMS: [&str; 6] = [
    "talk",
    "board",
    "both",
    "automations",
    "artifacts",
    "settings",
];
/// The sections of a project's settings (`PROJECT_SETTINGS_SECTIONS`).
const SECTIONS: [&str; 7] = [
    "general",
    "code",
    "tasks",
    "rules",
    "running",
    "instructions",
    "notes",
];

impl ProjectSearch {
    /// What an address asks a project to open on (`projectSearchOf`), from its search's parameters.
    fn of(param: impl Fn(&str) -> Option<String>) -> ProjectSearch {
        ProjectSearch {
            room: param("room").filter(|room| ROOMS.contains(&room.as_str())),
            section: param("section").filter(|section| SECTIONS.contains(&section.as_str())),
            automation: param("automation"),
        }
    }

    /// Its parameters, as an address says them, in the renderer's order.
    fn pairs(&self) -> Vec<(&'static str, &str)> {
        [
            ("room", self.room.as_deref()),
            ("section", self.section.as_deref()),
            ("automation", self.automation.as_deref()),
        ]
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?)))
        .collect()
    }
}

impl Place {
    /// A place on a workspace.
    pub fn on(workspace: impl Into<String>, at: At) -> Place {
        Place {
            workspace: workspace.into(),
            at,
        }
    }

    /// Home, on this computer's workspace.
    pub fn home() -> Place {
        Place::on(HERE, At::Home { chat: None })
    }

    /// A project, on this computer's workspace, as it opens with nothing asked.
    pub fn project(project_id: impl Into<String>) -> Place {
        Place::on(
            HERE,
            At::Project {
                project_id: project_id.into(),
                search: ProjectSearch::default(),
            },
        )
    }

    /// A task's conversation, on this computer's workspace.
    pub fn thread(thread_id: impl Into<String>) -> Place {
        Place::on(
            HERE,
            At::Thread {
                thread_id: thread_id.into(),
            },
        )
    }

    /// The same place on another workspace.
    pub fn in_workspace(self, workspace: impl Into<String>) -> Place {
        Place {
            workspace: workspace.into(),
            ..self
        }
    }

    /// The place an address names on this computer's workspace, with or without its `#`; none for one the window has
    /// no screen at.
    pub fn parse(address: &str) -> Option<Place> {
        Place::parse_on(HERE, address)
    }

    /// The place an address names on a workspace.
    pub fn parse_on(workspace: &str, address: &str) -> Option<Place> {
        let address = address.strip_prefix('#').unwrap_or(address);
        let (path, search) = address.split_once('?').unwrap_or((address, ""));
        let param = |name: &str| {
            search
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(key, _)| *key == name)
                .map(|(_, value)| decode(value))
                .filter(|value| !value.is_empty())
        };
        let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        let one = |part: &str| (!part.is_empty()).then(|| decode(part));
        let at = match parts.as_slice() {
            [] => At::Home {
                chat: param("chat"),
            },
            ["new"] => At::New,
            ["projects", id] => At::Project {
                project_id: one(id)?,
                search: ProjectSearch::of(param),
            },
            ["threads", id] => At::Thread {
                thread_id: one(id)?,
            },
            ["settings", section] => At::Settings {
                section: one(section)?,
                worker: param("worker"),
            },
            ["pages", owner] => At::Page { owner: one(owner)? },
            ["althar"] => At::Althar,
            _ => return None,
        };
        Some(Place::on(workspace, at))
    }

    /// Its address on its workspace, as a link to it says it.
    pub fn address(&self) -> String {
        match &self.at {
            At::Home { chat: None } => "#/".into(),
            At::Home { chat: Some(chat) } => format!("#/?chat={}", encode(chat)),
            At::New => "#/new".into(),
            At::Project { project_id, search } => {
                let pairs = search.pairs();
                let mut address = format!("#/projects/{}", encode(project_id));
                for (at, (name, value)) in pairs.into_iter().enumerate() {
                    address.push(if at == 0 { '?' } else { '&' });
                    address.push_str(name);
                    address.push('=');
                    address.push_str(&encode(value));
                }
                address
            }
            At::Thread { thread_id } => format!("#/threads/{}", encode(thread_id)),
            At::Settings { section, worker } => {
                let search = (worker.as_ref())
                    .map_or_else(String::new, |id| format!("?worker={}", encode(id)));
                format!("#/settings/{}{search}", encode(section))
            }
            At::Page { owner } => format!("#/pages/{}", encode(owner)),
            At::Althar => "#/althar".into(),
        }
    }

    /// Althar's settings on a section.
    pub fn settings(section: impl Into<String>) -> Place {
        Place::on(
            HERE,
            At::Settings {
                section: section.into(),
                worker: None,
            },
        )
    }

    /// The project it is, where it is one.
    pub fn project_id(&self) -> Option<&str> {
        match &self.at {
            At::Project { project_id, .. } => Some(project_id),
            _ => None,
        }
    }
}

/// Percent-encodes what an address can't carry as it is, as `encodeURIComponent` does.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Reads what `encode` wrote; a `%` that isn't followed by two hex digits stays as it is.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |at: usize| bytes.get(at).and_then(|byte| (*byte as char).to_digit(16));
        match (bytes[at], hex(at + 1), hex(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, ..) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(
        id: &str,
        room: Option<&str>,
        section: Option<&str>,
        automation: Option<&str>,
    ) -> Place {
        Place::on(
            HERE,
            At::Project {
                project_id: id.into(),
                search: ProjectSearch {
                    room: room.map(str::to_owned),
                    section: section.map(str::to_owned),
                    automation: automation.map(str::to_owned),
                },
            },
        )
    }

    #[test]
    fn reads_every_address_the_router_has() {
        assert_eq!(Place::parse("#/"), Some(Place::home()));
        assert_eq!(Place::parse(""), Some(Place::home()));
        assert_eq!(
            Place::parse("#/?chat=thr_1"),
            Some(Place::on(
                HERE,
                At::Home {
                    chat: Some("thr_1".into())
                }
            ))
        );
        assert_eq!(Place::parse("#/new"), Some(Place::on(HERE, At::New)));
        assert_eq!(
            Place::parse("#/projects/proj_1"),
            Some(Place::project("proj_1"))
        );
        assert_eq!(
            Place::parse("#/threads/thr_1"),
            Some(Place::thread("thr_1"))
        );
        assert_eq!(
            Place::parse("#/settings/agents"),
            Some(Place::on(
                HERE,
                At::Settings {
                    section: "agents".into(),
                    worker: None,
                }
            ))
        );
        assert_eq!(
            Place::parse("#/pages/task_1"),
            Some(Place::on(
                HERE,
                At::Page {
                    owner: "task_1".into()
                }
            ))
        );
        assert_eq!(
            Place::parse("#/althar?view=coming"),
            Some(Place::on(HERE, At::Althar))
        );
        assert_eq!(Place::parse("#/nowhere/at/all"), None);
        assert_eq!(Place::parse("#/projects/"), None);
    }

    #[test]
    fn keeps_what_a_project_address_asks_and_leaves_out_what_it_cant_be() {
        assert_eq!(
            Place::parse("/projects/proj_1?room=settings&section=rules&automation=aut_1"),
            Some(project(
                "proj_1",
                Some("settings"),
                Some("rules"),
                Some("aut_1")
            ))
        );
        assert_eq!(
            Place::parse("/projects/proj_1?room=board&section=x"),
            Some(project("proj_1", Some("board"), None, None))
        );
        assert_eq!(
            Place::parse("/projects/proj_1?room=attic&automation=new"),
            Some(project("proj_1", None, None, Some("new")))
        );
    }

    #[test]
    fn says_each_place_as_it_reads_it_back_on_its_workspace() {
        let places = [
            Place::home(),
            Place::on(
                HERE,
                At::Home {
                    chat: Some("thr 1/ü".into()),
                },
            ),
            Place::on(HERE, At::New),
            Place::project("proj_1"),
            project("proj_1", Some("both"), None, None),
            project("proj_1", Some("settings"), Some("notes"), Some("a b")),
            Place::thread("thr_1"),
            Place::on(
                HERE,
                At::Settings {
                    section: "this-mac".into(),
                    worker: None,
                },
            ),
            Place::on(
                HERE,
                At::Settings {
                    section: "computers".into(),
                    worker: Some("wrk_1".into()),
                },
            ),
            Place::on(
                HERE,
                At::Page {
                    owner: "task_1".into(),
                },
            ),
            Place::on(HERE, At::Althar),
        ];
        for place in places {
            assert_eq!(
                Place::parse(&place.address()),
                Some(place.clone()),
                "{}",
                place.address()
            );
            let elsewhere = place.clone().in_workspace("ws_2");
            assert_eq!(Place::parse_on("ws_2", &place.address()), Some(elsewhere));
        }
        assert_eq!(Place::thread("thr_1").address(), "#/threads/thr_1");
    }
}
