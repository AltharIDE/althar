//! A computer for the tests: two apps open and one installed, each window holding what was typed in it
//! (`main/computer/testNative.ts`). The driver itself has its own check, on a real screen.

use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{Value, json};

use super::sessions::{NativeResult, Worker};

const PICTURE: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO8B3ioAAAAASUVORK5CYII=";

#[derive(Default)]
pub struct FakeWorker {
    /// What is written in each window, and what the first exported.
    written: Mutex<(HashMap<String, String>, String)>,
}

fn window(pid: i64, app: &str, title: &str) -> Value {
    json!({ "pid": pid, "handle": (pid - 20).to_string(), "app": app, "title": title })
}

impl Worker for FakeWorker {
    fn run(&self, call: Value) -> Result<NativeResult, String> {
        let mut written = self
            .written
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let (texts, exported) = &mut *written;
        let key = (call["target"]["handle"].as_str())
            .unwrap_or("desktop")
            .to_owned();
        let came = match call["op"].as_str().unwrap_or_default() {
            "inventory" => json!({ "kind": "inventory", "value": {
                "apps": [{ "name": "Planner", "path": "/Applications/Planner.app", "bundleId": "com.example.planner", "running": false }],
                "windows": [
                    window(21, "Writer", "Computer Writer fixture"),
                    window(22, "Reader", "Computer Reader fixture"),
                ],
            }}),
            "launch" => {
                let app = &call["app"];
                if app["name"] != "Planner" && app["path"] != "/Applications/Planner.app" {
                    let name = app["name"].as_str().unwrap_or_default();
                    return Err(format!("{name} didn’t open (app_not_found)."));
                }
                json!({ "kind": "launched", "windows": [window(23, "Planner", "Today")] })
            }
            "observe" => {
                let id = "12345678-1234-1234-1234-123456789abc";
                let note = texts.get(&key).map_or("", String::as_str);
                let way = if key == "1" { "Export" } else { "Import" };
                let text = format!(
                    "Observation {id}\ne1 textbox \"Note\" \"{note}\"\ne2 button \"{way} note\""
                );
                json!({
                    "kind": "observed",
                    "observation": id,
                    "answer": { "text": text },
                    "picture": { "mimeType": "image/png", "data": PICTURE },
                    "frame": { "width": 600, "height": 400 },
                })
            }
            "act" => {
                let action = &call["action"];
                if action["op"] == "type" {
                    let text = action["text"].as_str().unwrap_or_default().to_owned();
                    texts.insert(key.clone(), text);
                }
                if action["op"] == "click" && action["at"]["element"] == "e2" {
                    match key.as_str() {
                        "1" => *exported = texts.get("1").cloned().unwrap_or_default(),
                        "2" => {
                            texts.insert(key, exported.clone());
                        }
                        _ => {}
                    }
                }
                json!({ "kind": "acted", "answer": { "text": "Input sent." } })
            }
            other => return Err(format!("Nothing here does {other}.")),
        };
        serde_json::from_value(came).map_err(|why| why.to_string())
    }

    fn stop(&self, gone: Box<dyn FnOnce() + Send>) {
        gone();
    }
}
