//! Every answer in words for the agent: what the page tools say when a page can't be opened or driven, what is open
//! beside a conversation, what an action did and what the page's guards did meanwhile. English whatever the window's
//! locale, as in the TypeScript (`words` in `drive.ts`, which `@althar/words` does not hold). Ports the "Words" part
//! of `apps/desktop/src/main/browser/drive.ts`.
//!
//! `Refusal`, `SignInService` and `PageLine` are `addresses.ts`' and `page.ts`' types; they are said here as the
//! words need them (`asked` is the permission's name as a string).

use serde_json::Value;

use crate::devices::{Viewport, device_of};
use crate::driving::{Found, Layout, ScrolledTo, Snapshot, Target};
use crate::element_words::{element_line, num, selector_line};
use crate::picked::{cut, units};

/// Why an address is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    File,
    Scheme,
    Address,
}

/// The services whose sign-ins happen in the person's own browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInService {
    Claude,
    GitHub,
    GitLab,
    Linear,
}

impl SignInService {
    pub const fn as_str(self) -> &'static str {
        match self {
            SignInService::Claude => "Claude",
            SignInService::GitHub => "GitHub",
            SignInService::GitLab => "GitLab",
            SignInService::Linear => "Linear",
        }
    }
}

/// The one quiet line under the page's bar, where something was refused, sent out, asked for or went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageLine {
    Refused { refusal: Refusal },
    SignIn { service: SignInService },
    Asked { asked: String, host: String },
    Download { name: String, offered: bool },
    Failed { host: String },
    Preview,
    Gone,
}

/// Whose conversation a page is beside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whose {
    Task,
    Project,
}

pub fn beside(whose: Whose) -> &'static str {
    match whose {
        Whose::Task => "beside this task",
        Whose::Project => "beside this project’s conversation",
    }
}

/// A target as the agent gave it, for a sentence about it.
pub fn target_words(target: Option<&Target>) -> String {
    match target {
        None => "the page".to_string(),
        Some(target) => match &target.r#ref {
            Some(r#ref) => r#ref.clone(),
            None => format!("`{}`", target.selector.as_deref().unwrap_or("")),
        },
    }
}

// ─── What the page tools answer, written for agents ────────────────────

pub const NO_PAGE: &str = "That isn’t a page Althar can open.";
pub const QUITTING: &str = "Althar is quitting, so the page is going.";
pub const NOT_READY: &str = "Althar’s pages aren’t ready yet.";
/// An address that isn't a web address, typed in to open.
pub const NOT_AN_ADDRESS: &str =
    "That isn’t a web address. Give one such as http://localhost:5173/ or example.com.";
pub const NO_TUNNEL: &str = "Althar couldn’t reach that run on its worker. Check that it is still running, then open it again.";
/// The driver's answer couldn't be read.
pub const UNREADABLE: &str = "The page answered in a way Althar couldn’t read, so nothing was done. Take a new snapshot and try again.";
/// A call that waited its turn behind one the person's input stopped.
pub const YIELDED_QUEUED: &str = "The person clicked, typed or scrolled in the page while this waited its turn, so it wasn’t done. Take a new snapshot to see where the page is now.";
/// The person is pointing at the page to comment, and every press in it is theirs.
pub const POINTING: &str = "The person is pointing at the page to comment on it, so Althar left the page alone. Try again once their comment is sent or closed.";
/// What the runtime gave up on before its turn came: nobody hears this, but it is said all the same.
pub const GAVE_UP: &str = "This was stopped before it was done: the call it came with was over.";
pub const NO_DIALOG: &str = "No dialog is open on the page now.";
/// The page's beforeunload asked to stay, as an agent's action left it.
pub const LEFT_UNSAVED: &str = "The page asked to stay, as a page does when something in it isn’t saved; it was left all the same.";
/// A wait whose looks at the page went unanswered.
pub const UNANSWERED: &str = "the page didn’t answer when Althar looked";
pub const STILL_LOADING: &str = "The page was still loading when this was read, so it may change.";

pub fn no_window(whose: Whose) -> String {
    format!(
        "Althar has no window open, so there is no page {} to read or drive. Open Althar’s window and ask again.",
        beside(whose)
    )
}

pub fn nothing_open(whose: Whose) -> String {
    format!(
        "Nothing is open {}. page_open opens it at an address.",
        beside(whose)
    )
}

pub fn could_not(why: &str) -> String {
    format!("The page couldn’t do that: {why}")
}

pub fn yielded(done: &str) -> String {
    let done = if done.is_empty() {
        String::new()
    } else {
        format!(" ({done})")
    };
    format!(
        "The person clicked, typed or scrolled in the page while you acted on it, so the action stopped{done}. Take a new snapshot to see where the page is now."
    )
}

pub fn stale_ref(r#ref: &str) -> String {
    format!(
        "{} is from a snapshot of the page as it was before it loaded again, so it may name something else now. Take a new snapshot and use its refs.",
        r#ref
    )
}

// ─── Dialogs ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogType {
    Alert,
    Confirm,
    Prompt,
}

impl DialogType {
    /// The name DevTools and the helper say it by.
    pub const fn as_str(self) -> &'static str {
        match self {
            DialogType::Alert => "alert",
            DialogType::Confirm => "confirm",
            DialogType::Prompt => "prompt",
        }
    }
}

/// A dialog the page opened: an alert, a confirm or a prompt, which holds everything in the page until it is answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageDialog {
    pub r#type: DialogType,
    pub message: String,
    /// What a prompt offers to start with.
    pub default_prompt: String,
}

const LONGEST_DIALOG: usize = 500;

fn dialog_name(kind: DialogType) -> &'static str {
    match kind {
        DialogType::Alert => "an alert",
        DialogType::Confirm => "a confirm dialog",
        DialogType::Prompt => "a prompt",
    }
}

/// A dialog's type as the debugger says it, and what it says, cut where it is long; `None` for one this page never
/// shows (a leave-page one).
pub fn dialog_of(params: &Value) -> Option<PageDialog> {
    if !params.is_object() {
        return None;
    }
    let r#type = match params.get("type").and_then(Value::as_str)? {
        "alert" => DialogType::Alert,
        "confirm" => DialogType::Confirm,
        "prompt" => DialogType::Prompt,
        _ => return None,
    };
    let said = params.get("message").and_then(Value::as_str).unwrap_or("");
    let default_prompt = params
        .get("defaultPrompt")
        .and_then(Value::as_str)
        .map_or("", |d| cut(d, LONGEST_DIALOG));
    Some(PageDialog {
        r#type,
        message: if units(said) > LONGEST_DIALOG {
            format!("{}…", cut(said, LONGEST_DIALOG))
        } else {
            said.to_string()
        },
        default_prompt: default_prompt.to_string(),
    })
}

/// That the page shows a dialog, which nothing in it gets past until it is answered; `during` where the lead's own
/// action opened it.
pub fn dialog_words(dialog: &PageDialog, during: bool) -> String {
    let saying = if dialog.message.is_empty() {
        String::new()
    } else {
        format!(" saying “{}”", dialog.message)
    };
    let what = format!("{}{saying}", dialog_name(dialog.r#type));
    let how = match dialog.r#type {
        DialogType::Alert => "page_dialog closes it",
        DialogType::Confirm => "page_dialog answers it, OK with accept or Cancel without",
        DialogType::Prompt => "page_dialog answers it, with text to give it, or cancels it",
    };
    let lead = if during {
        format!("As you acted, the page opened {what}")
    } else {
        format!("The page shows {what}")
    };
    format!(
        "{lead}, and nothing in it runs until it is answered: {how}. The person can answer it too."
    )
}

/// What answering a dialog did, in words.
pub fn answered_words(dialog: &PageDialog, accept: bool, text: Option<&str>) -> String {
    let about = if dialog.message.is_empty() {
        String::new()
    } else {
        format!(" “{}”", dialog.message)
    };
    match dialog.r#type {
        DialogType::Alert => format!("Closed the alert{about}."),
        DialogType::Confirm => {
            format!(
                "Answered {} to the confirm dialog{about}.",
                if accept { "OK" } else { "Cancel" }
            )
        }
        DialogType::Prompt if accept => {
            format!(
                "Answered the prompt{about} with “{}”.",
                text.unwrap_or(&dialog.default_prompt)
            )
        }
        DialogType::Prompt => format!("Cancelled the prompt{about}."),
    }
}

// ─── Refusals, sign-ins and the page's guards ──────────────────────────

/// Why the page was asked to go where it isn't allowed: `open` is the lead asking to go there, `action` is something
/// its action would have caused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    Open,
    Action,
}

/// Why an address or a move to one is refused, for the lead.
pub fn refusal_words(refusal: Refusal, cause: Cause, scheme: &str) -> String {
    let stayed = "so the page stayed where it was.";
    if cause == Cause::Open {
        return match refusal {
            Refusal::File => format!(
                "Files on this computer don’t open here: only http and https web pages do, {stayed}"
            ),
            Refusal::Scheme => {
                let not = if scheme.is_empty() {
                    String::new()
                } else {
                    format!(", not {scheme} addresses")
                };
                format!("Only http and https web pages open here{not}, {stayed}")
            }
            Refusal::Address => NOT_AN_ADDRESS.to_string(),
        };
    }
    match refusal {
        Refusal::File => {
            format!(
                "That would have taken the page to a file on this computer. Only http and https web pages open here, {stayed}"
            )
        }
        Refusal::Scheme => {
            format!(
                "That would have taken the page to something that isn’t a web page. Only http and https web pages open here, {stayed}"
            )
        }
        Refusal::Address => format!(
            "That would have taken the page to something that isn’t a web address, {stayed}"
        ),
    }
}

pub fn sign_in_words(service: SignInService, cause: Cause) -> String {
    format!(
        "{} {}’s sign-in. Sign-ins to Claude, GitHub, GitLab and Linear happen in the person’s own browser, never in this page: Althar opened it there, and this page stayed where it was. Ask the person to sign in if you need it.",
        if cause == Cause::Open {
            "That is"
        } else {
            "That led to"
        },
        service.as_str()
    )
}

/// What the page's guards did while an action ran, as a sentence; `None` for a line that is about the page and not the action.
pub fn line_words(line: Option<&PageLine>) -> Option<String> {
    let host_or_page = |host: &str| {
        if host.is_empty() {
            "The page".to_string()
        } else {
            host.to_string()
        }
    };
    Some(match line? {
        PageLine::Refused { refusal } => refusal_words(*refusal, Cause::Action, ""),
        PageLine::SignIn { service } => sign_in_words(*service, Cause::Action),
        PageLine::Asked { asked, host } => {
            format!(
                "{} asked for the {asked}, which pages here never get.",
                host_or_page(host)
            )
        }
        PageLine::Download { name, offered } => format!(
            "The page tried to download {}. Downloads are refused here{}.",
            if name.is_empty() { "a file" } else { name },
            if *offered {
                ", and offered to the person’s browser instead"
            } else {
                ""
            }
        ),
        PageLine::Preview => {
            "A worker preview file failed to load. Check page_logs and reload the page.".to_string()
        }
        PageLine::Failed { host } => format!("{} didn’t answer.", host_or_page(host)),
        PageLine::Gone => {
            "The page’s process stopped. page_move with reload starts it again.".to_string()
        }
    })
}

pub fn viewport_words(viewport: Viewport) -> String {
    let Some(device) = device_of(viewport) else {
        return "fit (the panel’s own size)".to_string();
    };
    format!(
        "{} ({}×{}{})",
        viewport.as_str(),
        num(device.width),
        num(device.height),
        if device.mobile {
            ", a touch screen with a mobile browser’s agent"
        } else {
            ""
        }
    )
}

/// Where a page is, for the lead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Beside,
    Tab,
    Waiting,
    Asleep,
}

pub fn place_words(place: Place) -> &'static str {
    match place {
        Place::Beside => "beside the conversation, on screen",
        Place::Tab => "in a tab of its own, on screen",
        Place::Waiting => {
            "open but not on screen now (another screen is in front); it shows when the conversation does"
        }
        Place::Asleep => "asleep; it wakes where it was when a tool needs it",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageFacts {
    pub whose: Whose,
    pub window: bool,
    pub open: bool,
    pub address: String,
    pub title: String,
    pub viewport: Viewport,
    pub place: Place,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub line: Option<PageLine>,
    pub mark: u64,
    /// A dialog the page shows now, which holds it until answered.
    pub dialog: Option<PageDialog>,
}

pub fn shown(address: &str, title: &str) -> String {
    let address = if address.is_empty() {
        "a blank page"
    } else {
        address
    };
    if title.is_empty() {
        address.to_string()
    } else {
        format!("{address} (“{title}”)")
    }
}

/// What is open beside a conversation: for page_state.
pub fn state_words(facts: &PageFacts) -> String {
    let window = if facts.window {
        None
    } else {
        Some("Althar’s window: not open, so the other page tools wait until it is.".to_string())
    };
    if !facts.open {
        let mut lines = vec![nothing_open(facts.whose)];
        lines.extend(window);
        return lines.join("\n");
    }
    let history: Vec<&str> = [
        facts.back.then_some("back is possible"),
        facts.forward.then_some("forward is possible"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut lines = vec![
        format!(
            "Page {}: {}",
            beside(facts.whose),
            shown(&facts.address, &facts.title)
        ),
        format!("Shown: {}", place_words(facts.place)),
        format!("Viewport: {}", viewport_words(facts.viewport)),
    ];
    if facts.place != Place::Asleep {
        lines.push(format!(
            "{}History: {}",
            if facts.loading { "Loading now. " } else { "" },
            if history.is_empty() {
                "none".to_string()
            } else {
                history.join(", ")
            }
        ));
    }
    if let Some(says) = line_words(facts.line.as_ref()) {
        lines.push(format!("The page says: {says}"));
    }
    if let Some(dialog) = &facts.dialog {
        lines.push(dialog_words(dialog, false));
    }
    lines.extend(window);
    lines.push(format!("Log mark: {}", facts.mark));
    lines.join("\n")
}

/// What a read of a page starts with: where it is.
pub fn page_header(address: &str, title: &str, viewport: Viewport) -> String {
    let at = if viewport == Viewport::Fit {
        String::new()
    } else {
        format!(" · viewport {}", viewport_words(viewport))
    };
    format!("Page: {}{at}", shown(address, title))
}

pub fn snapshot_words(header: &str, snapshot: &Snapshot, scope: Option<&Target>) -> String {
    let mut lines = vec![header.to_string()];
    if scope.is_some() {
        lines.push(format!("Scope: {}", target_words(scope)));
    }
    lines.push(snapshot.text.clone());
    if snapshot.truncated {
        lines.push(format!(
            "(Stopped at {} elements. Pass ref or selector to read one part of the page.)",
            num(snapshot.nodes)
        ));
    }
    lines.join("\n")
}

/// The name of an element as the lead reads it: `button “Save”`.
pub fn named(found: &Found) -> String {
    if found.name.is_empty() {
        found.role.clone()
    } else {
        format!("{} “{}”", found.role, found.name)
    }
}

/// An action's answer: what it did, to what, then the notes the page added.
pub fn acted(verb: &str, found: Option<&Found>, notes: &[&str]) -> String {
    let mut lines = vec![match found {
        None => format!("{verb}."),
        Some(found) => format!("{verb} {}.", named(found)),
    }];
    if let Some(found) = found {
        lines.push(element_line(&found.picked));
        lines.push(selector_line(&found.picked.selector));
    }
    lines.extend(
        notes
            .iter()
            .filter(|note| !note.is_empty())
            .map(|note| note.to_string()),
    );
    lines.join("\n")
}

/// That the page went somewhere, or didn't, after an action; `""` where it stayed.
pub fn moved_words(before: &str, address: &str, title: &str) -> String {
    if before == address {
        String::new()
    } else {
        format!("The page is now at {}.", shown(address, title))
    }
}

pub fn covered_words(covered: Option<&str>) -> String {
    covered.map_or(String::new(), |covered| {
        format!("`{covered}` was over it, so the press went to that.")
    })
}

pub fn scrolled_words(scrolled: &ScrolledTo, layout: Option<&Layout>) -> String {
    let at = if scrolled.at_end {
        " (the end)"
    } else if scrolled.at_start {
        " (the start)"
    } else {
        ""
    };
    let of = layout.map_or(String::new(), |layout| {
        format!(
            " of a {}×{} page, seen through {}×{}",
            num(layout.content_width),
            num(layout.content_height),
            num(layout.width),
            num(layout.height)
        )
    });
    format!(
        "Scrolled to {}, {}{at}{of}.",
        num(js_round(scrolled.x)),
        num(js_round(scrolled.y))
    )
}

fn js_round(x: f64) -> f64 {
    crate::picked::js_round(x)
}
