//! PostHog, as Electron's main reached it with posthog-node: events sent to `{host}/batch/`, each with the install's
//! random id, when it happened and an id of its own (UUID v7), over the app's own network, from a thread of the
//! sender's own so nothing waits for it. Every attempt asks the person's switch again as it goes, so one prepared or
//! tried again after it was turned off never leaves. Usage data and crash reports each have one.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

use serde_json::{Map, Value, json};

use crate::diagnostics::logs::stamp;
use crate::net;

/// The system, as PostHog's own SDKs name it.
pub fn system_name(platform: &str) -> &str {
    match platform {
        "darwin" => "Mac OS X",
        "win32" => "Windows",
        "linux" => "Linux",
        other => other,
    }
}

/// Where events go: PostHog's project key and host. Empty, and nothing is ever sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    pub key: String,
    pub host: String,
}

impl Target {
    /// As the build has it: a packaged build is given PostHog's key and host as it is built (`ALTHAR_POSTHOG_KEY`,
    /// `ALTHAR_POSTHOG_HOST`), every other build none; where the build honours test hooks, the end-to-end tests'
    /// PostHog on this computer (`ALTHAR_FAKE_POSTHOG`), under a key of its own.
    pub fn of_build(test_hooks: bool) -> Target {
        let fake = if test_hooks {
            std::env::var("ALTHAR_FAKE_POSTHOG").unwrap_or_default()
        } else {
            String::new()
        };
        if !fake.is_empty() {
            return Target {
                key: "phc_fake".to_owned(),
                host: fake,
            };
        }
        Target {
            key: option_env!("ALTHAR_POSTHOG_KEY")
                .unwrap_or_default()
                .to_owned(),
            host: option_env!("ALTHAR_POSTHOG_HOST")
                .unwrap_or_default()
                .to_owned(),
        }
    }

    pub fn sends(&self) -> bool {
        !self.key.is_empty() && !self.host.is_empty()
    }
}

/// An event as PostHog takes it, with what posthog-node adds to every one after its `before_send`: the library, that it
/// came from a server's client (no browser's), and GeoIP never looked up.
pub fn event(
    distinct_id: &str,
    name: &str,
    mut properties: Map<String, Value>,
    at: SystemTime,
) -> Value {
    properties.insert("$lib".into(), "althar-native".into());
    properties.insert("$lib_version".into(), crate::VERSION.into());
    properties.insert("$is_server".into(), true.into());
    properties.insert("$geoip_disable".into(), true.into());
    json!({
        "distinct_id": distinct_id,
        "event": name,
        "properties": properties,
        "timestamp": stamp(at),
        "uuid": uuid::Uuid::now_v7().to_string(),
    })
}

/// How many times a request is tried again, and how long between, as posthog-node does.
const RETRIES: u32 = 2;
const RETRY_DELAY: Duration = Duration::from_secs(3);

/// What is done once an event went, or was refused as it was.
pub type Done = Box<dyn FnOnce() + Send>;

/// Whether events may still go: asked before every attempt.
pub type Allowed = Arc<dyn Fn() -> bool + Send + Sync>;

enum Queued {
    Send(Value, Allowed, Option<Done>),
    Drained(Sender<()>),
}

/// A sender of events, on a thread of its own; cloned, the same.
#[derive(Clone)]
pub struct PostHog {
    queue: Arc<Mutex<Sender<Queued>>>,
}

impl PostHog {
    pub fn start(target: Target, name: &str) -> PostHog {
        let (queue, queued) = mpsc::channel();
        let _ = thread::Builder::new()
            .name(format!("althar-{name}"))
            .spawn(move || send_all(&target, queued, RETRY_DELAY));
        PostHog {
            queue: Arc::new(Mutex::new(queue)),
        }
    }

    /// Sends an event while `allowed` says it may; one that can't go is dropped.
    pub fn send(&self, event: Value, allowed: Allowed) {
        self.send_and(event, allowed, None);
    }

    /// The same, `done` once it went.
    pub fn send_and(&self, event: Value, allowed: Allowed, done: Option<Done>) {
        if let Ok(queue) = self.queue.lock() {
            let _ = queue.send(Queued::Send(event, allowed, done));
        }
    }

    /// Lets what is on its way finish, for at most `most`, as Althar quits.
    pub fn stop(&self, most: Duration) {
        let (done, drained) = mpsc::channel();
        if let Ok(queue) = self.queue.lock()
            && queue.send(Queued::Drained(done)).is_ok()
        {
            let _ = drained.recv_timeout(most);
        }
    }
}

fn send_all(target: &Target, queued: Receiver<Queued>, delay: Duration) {
    let url = format!("{}/batch/", target.host.trim_end_matches('/'));
    while let Ok(next) = queued.recv() {
        let (event, allowed, mut done) = match next {
            Queued::Send(event, allowed, done) => (event, allowed, done),
            Queued::Drained(done) => {
                let _ = done.send(());
                continue;
            }
        };
        for attempt in 0..=RETRIES {
            if !allowed() {
                break;
            }
            let body = json!({ "api_key": target.key, "batch": [event], "sent_at": stamp(SystemTime::now()) });
            let sent = net::agent_for(&url, Some(net::QUICK))
                .post(&url)
                .header("Content-Type", "application/json")
                .send(body.to_string());
            match sent {
                Ok(_) => {
                    if let Some(done) = done.take() {
                        done();
                    }
                    break;
                }
                // A request PostHog refused as it was is never tried again; one that didn't arrive may be.
                Err(ureq::Error::StatusCode(status))
                    if (400..500).contains(&status) && status != 429 =>
                {
                    if let Some(done) = done.take() {
                        done();
                    }
                    break;
                }
                Err(_) if attempt < RETRIES => thread::sleep(delay),
                Err(_) => {}
            }
        }
    }
}

#[cfg(test)]
pub mod fake {
    //! PostHog on this computer, as the end-to-end tests' is: what each request carried.

    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use serde_json::Value;

    /// Serves `/batch/` on this computer; what it was sent, each event.
    pub fn serve() -> (String, Arc<Mutex<Vec<Value>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
        let kept = heard.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; length];
                let _ = reader.read_exact(&mut body);
                if let Ok(said) = serde_json::from_slice::<Value>(&body) {
                    for event in said["batch"].as_array().cloned().unwrap_or_default() {
                        kept.lock().unwrap().push(event);
                    }
                }
                let mut stream = stream;
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"status\":\"Ok\"}");
            }
        });
        (host, heard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_each_event_to_the_batch_as_posthog_takes_it_and_nothing_once_the_switch_is_off() {
        let (host, heard) = fake::serve();
        let posthog = PostHog::start(
            Target {
                key: "phc_test".into(),
                host,
            },
            "posthog-test",
        );
        let mut properties = Map::new();
        properties.insert("launch".into(), "foreground".into());
        posthog.send(
            event(
                "install-1",
                "app_opened",
                properties.clone(),
                SystemTime::UNIX_EPOCH,
            ),
            Arc::new(|| true),
        );
        posthog.send(
            event(
                "install-1",
                "app_window_opened",
                Map::new(),
                SystemTime::now(),
            ),
            Arc::new(|| false),
        );
        posthog.stop(Duration::from_secs(10));
        let heard = heard.lock().unwrap().clone();
        assert_eq!(heard.len(), 1);
        assert_eq!(heard[0]["event"], "app_opened");
        assert_eq!(heard[0]["distinct_id"], "install-1");
        assert_eq!(heard[0]["timestamp"], "1970-01-01T00:00:00.000Z");
        assert_eq!(heard[0]["properties"]["launch"], "foreground");
        assert_eq!(heard[0]["uuid"].as_str().unwrap().len(), 36);
    }
}
