//! Web pages as agents see them: the page beside a conversation, read and driven by the conversation's agent (`page_*`,
//! packages/runtime/src/coordinator/tools/pageTools.ts; ADR-100), and a picture of any other (`screenshot`,
//! workspace/launches/launches.ts; ADR-097). The app has the pages, and answers in words for the agent.
//!
//! Whose page it is never comes from the agent: a tool takes no task or project, and its owner is read from the session that
//! calls, so a lead reaches no page but the one beside its task.

use althar_rt_read::host::settled_among;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::Failure;
use althar_tools::json::{said, written};
use althar_tools::registry::{Answer, Call};
use serde_json::{Value, json};
use url::Url;

use super::app::{PageAnswer, Screenshot};
use super::planner::{Planning, text, there};

/// The tools of the page, by name.
pub(super) const PAGE_TOOLS: [&str; 16] = [
    "page_state",
    "page_open",
    "page_move",
    "page_viewport",
    "page_snapshot",
    "page_screenshot",
    "page_logs",
    "page_click",
    "page_hover",
    "page_type",
    "page_press",
    "page_scroll",
    "page_select",
    "page_wait",
    "page_evaluate",
    "page_dialog",
];

/// A call as its reading has it, as the app is sent it.
pub(super) fn sent(call: Option<&Json>) -> Value {
    // What a reading answers is JSON, so it reads as it was written.
    let written = call.map(written).unwrap_or_default();
    serde_json::from_str(&written).unwrap_or(Value::Null)
}

/// Whose page is beside the conversation.
fn owner_of(access: &Access) -> Result<&str, Failure> {
    let refused = |words: &str| Err(Failure::Refused(words.to_owned()));
    match (access.role, &access.task_id) {
        (Role::Coordinator, _) => Ok(&access.project_id),
        (Role::Lead, Some(task_id)) => Ok(task_id),
        (Role::Lead, None) => {
            refused("You have no task of your own, so there is no page beside you.")
        }
        _ => refused("Only a task’s lead and the project’s coordinator have a page."),
    }
}

/// Each of the page's tools: what the agent asked of its page, carried to where the page is.
pub(super) async fn page(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let owner = owner_of(&call.access)?.to_owned();
    let app = there(
        &planner.app,
        "This Althar can’t drive pages: only the desktop app has them.",
    )?;
    let asked = [owner.clone()];
    // Done with, a task's page is closed with it, and a removed project's too.
    let over = planner.read(move |connection| settled_among(connection, &asked));
    if over.await.is_ok_and(|over| !over.is_empty()) {
        let why = match call.access.role {
            Role::Coordinator => "This project was removed, so its page is closed.",
            _ => "This task is done, so its page is closed.",
        };
        return Err(Failure::Refused(why.to_owned()));
    }
    let answered = app.page(&owner, sent(call.input.as_ref())).await;
    let PageAnswer { text, picture } = answered.map_err(Failure::Refused)?;
    Ok(match picture {
        None => Answer::Text(text),
        Some(picture) => Answer::Picture {
            text,
            data: picture.png,
            mime_type: "image/png".to_owned(),
        },
    })
}

/// What a screenshot is of, in words for the agent beside it.
fn shot_words(shot: &Json, taken: &Screenshot) -> String {
    let of = |name: &str| shot.field(name).map(said).unwrap_or_default();
    let number = |of: f64| said(&Json::Number(of));
    let title = match taken.title.as_str() {
        "" => String::new(),
        title => format!(" (\"{title}\")"),
    };
    let part = match (text(shot, "selector"), shot.field("fullPage")) {
        (Some(selector), _) => format!(", the element {selector}"),
        (None, Some(Json::Bool(true))) => ", the whole page".to_owned(),
        _ => String::new(),
    };
    format!(
        "A screenshot of {}{title}{part}, at a {}×{} viewport: {}×{} pixels, at 1×.",
        of("url"),
        of("width"),
        of("height"),
        number(taken.width),
        number(taken.height)
    )
}

/// Where what Althar runs answers, of the addresses each says: the origin of each one that is an address.
fn origins_of(running: &[String]) -> Vec<String> {
    let origins = running.iter().filter_map(|one| Url::parse(one).ok());
    origins
        .map(|url| url.origin().ascii_serialization())
        .collect()
}

/// `screenshot`: of a page the app draws itself, headless, outside the agent's sandbox.
pub(super) async fn screenshot(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let app = there(
        &planner.app,
        "This Althar can’t take screenshots: only the desktop app draws pages.",
    )?;
    let shot = call.input.unwrap_or_default();
    // What Althar runs for the project answers where it says, which may be by this computer's name rather than localhost.
    let running = planner.launches.answering(&call.access.project_id);
    let mut asked = sent(Some(&shot));
    asked["origins"] = json!(origins_of(&running));
    let taken = app.screenshot(asked).await;
    let taken = taken.map_err(|why| Failure::Refused(format!("Althar couldn’t take it: {why}")))?;
    Ok(Answer::Picture {
        text: shot_words(&shot, &taken),
        data: taken.png,
        mime_type: "image/png".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screenshot_says_what_it_is_of() {
        let taken = |title: &str| Screenshot {
            png: String::new(),
            width: 1280.0,
            height: 2400.0,
            title: title.to_owned(),
        };
        let shot = |more: &str| {
            serde_json::from_str::<Json>(&format!(
                r#"{{"url":"http://localhost:5173/","width":1280,"height":800,{more}}}"#
            ))
            .unwrap()
        };
        assert_eq!(
            shot_words(
                &shot(r#""fullPage":true,"selector":null"#),
                &taken("Ledger")
            ),
            "A screenshot of http://localhost:5173/ (\"Ledger\"), the whole page, at a 1280×800 viewport: 1280×2400 pixels, at 1×."
        );
        assert_eq!(
            shot_words(&shot(r##""fullPage":true,"selector":"#one""##), &taken("")),
            "A screenshot of http://localhost:5173/, the element #one, at a 1280×800 viewport: 1280×2400 pixels, at 1×."
        );
    }

    #[test]
    fn only_addresses_have_an_origin() {
        let running = ["http://localhost:5173/app?x=1", "nowhere"].map(str::to_owned);
        assert_eq!(origins_of(&running), ["http://localhost:5173"]);
    }
}
