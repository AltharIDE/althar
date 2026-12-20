//! Where the window is: a place, by its address as the renderer's router has it (hash history, `router.tsx`), so a
//! link, a notification or the edge that names a place today names the same one here.
//!
//! | Address | Place |
//! |---|---|
//! | `#/`, `#/?chat=<thread>` | Home, with a chat open in its middle |
//! | `#/new` | A new project |
//! | `#/projects/<id>`, `?room=talk|board|both|…` | A project, on a room |
//! | `#/threads/<id>` | A task's conversation |
//! | `#/settings/<section>` | Althar's settings |
//! | `#/pages/<owner>` | A web page in a tab of its own |
//! | `#/althar` | Althar's own tab |

/// A place in the window.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    Home {
        chat: Option<String>,
    },
    New,
    Project {
        project_id: String,
        room: Option<String>,
    },
    Thread {
        thread_id: String,
    },
    Settings {
        section: String,
    },
    Page {
        owner: String,
    },
    Althar,
}

impl Place {
    pub fn home() -> Place {
        Place::Home { chat: None }
    }

    pub fn project(project_id: impl Into<String>) -> Place {
        Place::Project {
            project_id: project_id.into(),
            room: None,
        }
    }

    pub fn thread(thread_id: impl Into<String>) -> Place {
        Place::Thread {
            thread_id: thread_id.into(),
        }
    }

    /// The place an address names, with or without its `#`; none for one the window has no screen at.
    pub fn parse(address: &str) -> Option<Place> {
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
        match parts.as_slice() {
            [] => Some(Place::Home {
                chat: param("chat"),
            }),
            ["new"] => Some(Place::New),
            ["projects", id] => Some(Place::Project {
                project_id: one(id)?,
                room: param("room"),
            }),
            ["threads", id] => Some(Place::Thread {
                thread_id: one(id)?,
            }),
            ["settings", section] => Some(Place::Settings {
                section: one(section)?,
            }),
            ["pages", owner] => Some(Place::Page { owner: one(owner)? }),
            ["althar"] => Some(Place::Althar),
            _ => None,
        }
    }

    /// Its address, as a link to it says it.
    pub fn address(&self) -> String {
        match self {
            Place::Home { chat: None } => "#/".into(),
            Place::Home { chat: Some(chat) } => format!("#/?chat={}", encode(chat)),
            Place::New => "#/new".into(),
            Place::Project {
                project_id,
                room: None,
            } => format!("#/projects/{}", encode(project_id)),
            Place::Project {
                project_id,
                room: Some(room),
            } => format!("#/projects/{}?room={}", encode(project_id), encode(room)),
            Place::Thread { thread_id } => format!("#/threads/{}", encode(thread_id)),
            Place::Settings { section } => format!("#/settings/{}", encode(section)),
            Place::Page { owner } => format!("#/pages/{}", encode(owner)),
            Place::Althar => "#/althar".into(),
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

    #[test]
    fn reads_every_address_the_router_has() {
        assert_eq!(Place::parse("#/"), Some(Place::home()));
        assert_eq!(Place::parse(""), Some(Place::home()));
        assert_eq!(
            Place::parse("#/?chat=thr_1"),
            Some(Place::Home {
                chat: Some("thr_1".into())
            })
        );
        assert_eq!(Place::parse("#/new"), Some(Place::New));
        assert_eq!(
            Place::parse("#/projects/proj_1"),
            Some(Place::project("proj_1"))
        );
        assert_eq!(
            Place::parse("/projects/proj_1?room=board&section=x"),
            Some(Place::Project {
                project_id: "proj_1".into(),
                room: Some("board".into())
            })
        );
        assert_eq!(
            Place::parse("#/threads/thr_1"),
            Some(Place::thread("thr_1"))
        );
        assert_eq!(
            Place::parse("#/settings/agents"),
            Some(Place::Settings {
                section: "agents".into()
            })
        );
        assert_eq!(
            Place::parse("#/pages/task_1"),
            Some(Place::Page {
                owner: "task_1".into()
            })
        );
        assert_eq!(Place::parse("#/althar?view=coming"), Some(Place::Althar));
        assert_eq!(Place::parse("#/nowhere/at/all"), None);
        assert_eq!(Place::parse("#/projects/"), None);
    }

    #[test]
    fn says_each_place_as_it_reads_it_back() {
        let places = [
            Place::home(),
            Place::Home {
                chat: Some("thr 1/ü".into()),
            },
            Place::New,
            Place::project("proj_1"),
            Place::Project {
                project_id: "proj_1".into(),
                room: Some("both".into()),
            },
            Place::thread("thr_1"),
            Place::Settings {
                section: "this-mac".into(),
            },
            Place::Page {
                owner: "task_1".into(),
            },
            Place::Althar,
        ];
        for place in places {
            assert_eq!(
                Place::parse(&place.address()),
                Some(place.clone()),
                "{}",
                place.address()
            );
        }
        assert_eq!(Place::thread("thr_1").address(), "#/threads/thr_1");
    }
}
