//! Whether each part of the person's own setup loads, held to the TypeScript's (packages/runtime/tests/agents/tools/
//! setupVectors.test.ts): each file as its agent reads it, what the agents' commands answer, and whole checks of a home,
//! with what each agent was asked and what was kept.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use althar_kit::js;
use althar_rt_place::agents::tools::setup::{
    Asking, Converses, Front, check, claude_answers, codex_answers, front_of, matcher_problem,
    plugin_problem,
};
use althar_skills::skill::Frontmatter;
use futures_util::future::BoxFuture;
use serde_json::{Map, Value, json};

use crate::support::{same, vectors};
use crate::tool_sync::computer;

/// The agents' commands as a case has them answer, each asked kept.
struct Says {
    said: Value,
    asked: Mutex<Vec<Value>>,
}

impl Converses for Says {
    fn converse(&self, asking: Asking) -> BoxFuture<'_, Option<String>> {
        let printed = self.said[asking.program].as_str().map(str::to_owned);
        let env = asking.env.iter().copied();
        let env: Map<String, Value> = env
            .map(|(name, value)| (name.into(), value.into()))
            .collect();
        self.asked.lock().unwrap().push(json!({
            "command": asking.program,
            "args": asking.args,
            "lines": (asking.lines)("/tmp/empty"),
            "env": env,
            "enough": printed.as_deref().map(asking.done),
        }));
        Box::pin(async move { printed })
    }
}

/// Writes a home's files, each last changed at a time.
fn put(home: &str, files: &Value, at: &str) {
    let changed = u64::try_from(js::date_parse(at).unwrap()).unwrap();
    let changed = SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(changed);
    for (path, holds) in files.as_object().into_iter().flatten() {
        let (file, holds) = (Path::new(home).join(path), holds.as_str().unwrap());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        if let Some(to) = holds.strip_prefix("-> ") {
            std::os::unix::fs::symlink(Path::new(home).join(to), file).unwrap();
            continue;
        }
        let holds = holds.replace("$HOME", home);
        let holds = holds.replace("$LONG", &"x".repeat(70 * 1024));
        std::fs::write(&file, holds).unwrap();
        let file = std::fs::File::options().write(true).open(file).unwrap();
        file.set_modified(changed).unwrap();
    }
}

async fn checked(given: &Value) -> Value {
    let folder = tempfile::tempdir().unwrap();
    let home = std::fs::canonicalize(folder.path()).unwrap();
    let home = home.to_str().unwrap();
    let before = "2026-11-08T08:00:00.000Z";
    put(home, &given["files"], before);
    if let Some(kept) = given.get("kept") {
        let kept = json!({ "profile/setup-health.json": kept.to_string() });
        put(home, &kept, before);
    }
    let theirs = Arc::new(computer(home));
    let profile: Arc<Path> = Path::new(home).join("profile").into();
    let mut gives = Vec::new();
    for step in given["checks"].as_array().unwrap() {
        let at = step["at"].as_str().unwrap();
        put(home, &step["write"], at);
        let says = Says {
            said: step.clone(),
            asked: Mutex::default(),
        };
        let done = check(&theirs, &profile, &says, || at.to_owned()).await;
        done.unwrap();
        let mut asked = says.asked.into_inner().unwrap();
        asked.sort_by_key(|one| one["command"].to_string());
        let kept = std::fs::read_to_string(profile.join("setup-health.json")).unwrap();
        let kept: Value = serde_json::from_str(&kept).unwrap();
        gives.push(json!({ "asked": asked, "kept": kept }));
    }
    let gives = Value::from(gives).to_string().replace(home, "$HOME");
    serde_json::from_str(&gives).unwrap()
}

fn front(text: &str) -> Value {
    let texts = |front: &Frontmatter| {
        let fields = front.data.iter();
        let texts = fields.filter_map(|(key, value)| Some((key.clone(), json!(value.text()?))));
        texts.collect::<Map<String, Value>>()
    };
    match front_of(text) {
        Front::None => json!({ "kind": "none" }),
        Front::Unreadable => json!({ "kind": "unreadable" }),
        Front::Read(front) => {
            json!({ "kind": "read", "texts": front.as_ref().map(texts).unwrap_or_default() })
        }
    }
}

/// Without when it was said, which what an answer is read as doesn't have yet.
fn untimed(mut heard: Value) -> Value {
    if let Some(heard) = heard.as_object_mut() {
        heard.remove("at");
    }
    heard
}

#[tokio::test]
async fn reads_the_persons_setup_as_the_typescript_does() {
    for (name, input, output) in vectors(include_str!("../vectors/tool-setup.json")) {
        let text = |field: &str| input.get(field).and_then(Value::as_str);
        let mine = if let Some(text) = text("front") {
            front(text)
        } else if let Some(matcher) = text("matcher") {
            let problem = matcher_problem(matcher);
            json!(problem.map(|one| json!({ "why": one.why, "runs": one.runs })))
        } else if let Some(plugin) = text("plugin") {
            let problem = plugin_problem(plugin);
            json!(problem.map(|one| json!({ "why": one.why, "loads": one.loads })))
        } else if let Some(printed) = text("claude") {
            untimed(json!(claude_answers(printed)))
        } else if let Some(printed) = text("codex") {
            untimed(json!(codex_answers(printed, &computer("/h"))))
        } else {
            checked(&input["home"]).await
        };
        same(&name, &mine, &output);
    }
}
