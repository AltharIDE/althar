//! `inside <what>`: the page on show, in its tab or beside its conversation, from the inside, for the specs
//! (`e2e/driver/page.ts`):
//!
//! - `inside shown`: whose it is, where it is laid out in the window, and whether it has the keys; null with none;
//! - `inside eval <script>`: what a JSON string of a script comes to in it, run as its own are;
//! - `inside focus`: gives it the keys;
//! - `inside drive <owner> <call>`: starts a call of the agents' browser tools on its owner's page, answered at once by
//!   its number, and `inside driven <number>`: what it came to, its picture whole; null until it has;
//! - `inside at <address>`: goes to a place of the window's by its address, as a reload comes back to it;
//! - `inside hold`, `inside held`, `inside go`: holds the text an agent types next, says whether one is held, lets it go.

use std::cell::RefCell;
use std::time::Duration;

use althar_web_view::PageView;
use althar_window::navigation::Place;
use althar_window::views::WindowView;
use gpui_kit::{AnyWindowHandle, AppContext as _, AsyncApp, Entity, Focusable as _};
use serde_json::{Value, json};

/// How long a script may take.
const ANSWERS: Duration = Duration::from_secs(10);

thread_local! {
    /// What each call driven came to, by its number.
    static DRIVEN: RefCell<Vec<Option<Value>>> = const { RefCell::new(Vec::new()) };
}

/// The page on show, with whose it is.
fn page(view: &Entity<WindowView>, cx: &mut AsyncApp) -> Option<(String, Entity<PageView>)> {
    cx.update(|cx| {
        let pane = crate::pages::on_show(view, cx)?;
        let pane = pane.read(cx);
        Some((pane.owner().to_owned(), pane.page()?.clone()))
    })
}

pub async fn answer(
    what: &str,
    rest: &str,
    view: &Entity<WindowView>,
    window: AnyWindowHandle,
    cx: &mut AsyncApp,
) -> Result<Value, String> {
    let none = || "no page on show".to_owned();
    match what {
        "shown" => {
            let Some((owner, page)) = page(view, cx) else {
                return Ok(json!({ "page": null }));
            };
            let read = cx.update_window(window, |_, window, cx| {
                let focused = page.focus_handle(cx).is_focused(window);
                (page.read(cx).laid_out_in(), focused)
            });
            let (bounds, focused) = read.map_err(|why| why.to_string())?;
            let bounds = bounds.map(|at| {
                json!({
                    "x": f32::from(at.origin.x), "y": f32::from(at.origin.y),
                    "width": f32::from(at.size.width), "height": f32::from(at.size.height),
                })
            });
            Ok(json!({ "page": { "owner": owner, "bounds": bounds, "focused": focused } }))
        }
        "eval" => {
            let (owner, _) = page(view, cx).ok_or_else(none)?;
            let script: String = serde_json::from_str(rest).map_err(|why| why.to_string())?;
            let beside = crate::pages::beside().ok_or_else(none)?;
            let evaluated = cx.background_executor().spawn(async move {
                let page = beside.page_of(&owner).ok_or("its page isn't open")?;
                let devtools = beside.web().devtools(page).ok_or("its page isn't open")?;
                let how = json!({
                    "expression": script, "returnByValue": true, "awaitPromise": true, "userGesture": true,
                });
                devtools.call("Runtime.evaluate", how, ANSWERS)
            });
            let said = evaluated.await?;
            match said.get("exceptionDetails") {
                Some(threw) => Err(format!("the script threw: {threw}")),
                None => Ok(json!({ "value": said["result"]["value"] })),
            }
        }
        "focus" => {
            let (_, page) = page(view, cx).ok_or_else(none)?;
            cx.update_window(window, |_, window, cx| {
                window.focus(&page.focus_handle(cx), cx);
            })
            .map_err(|why| why.to_string())?;
            Ok(json!({}))
        }
        "drive" => {
            let (owner, call) = rest.split_once(' ').ok_or("whose page, then the call")?;
            let call: Value = serde_json::from_str(call).map_err(|why| why.to_string())?;
            let (owner, beside) = (json!(owner), crate::pages::beside().ok_or_else(none)?);
            let driven = cx
                .background_executor()
                .spawn(async move { beside.call(&owner, &call) });
            let number = DRIVEN.with_borrow_mut(|all| {
                all.push(None);
                all.len() - 1
            });
            cx.foreground_executor()
                .spawn(async move {
                    let done = match driven.await {
                        Ok(value) => json!({ "value": value }),
                        Err(why) => json!({ "error": why }),
                    };
                    DRIVEN.with_borrow_mut(|all| all[number] = Some(done));
                })
                .detach();
            Ok(json!({ "number": number }))
        }
        "driven" => {
            let number: usize = rest.parse().map_err(|_| "which call, by its number")?;
            let done = DRIVEN.with_borrow_mut(|all| all.get_mut(number).and_then(Option::take));
            Ok(json!({ "done": done }))
        }
        "at" => {
            let place = Place::parse(rest).ok_or_else(|| format!("no place is at {rest}"))?;
            view.update(cx, |view, cx| view.go(place, cx));
            Ok(json!({}))
        }
        "hold" => {
            althar_web::held::hold();
            Ok(json!({}))
        }
        "held" => Ok(json!({ "held": althar_web::held::waiting() })),
        "go" => {
            althar_web::held::let_go();
            Ok(json!({}))
        }
        _ => Err(format!("nothing inside a page is {what}")),
    }
}
