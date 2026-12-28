//! What a turn says to the agent (packages/runtime/src/sessions/state.ts): the brief, then what was said.

use althar_agents::registry::Commands;
use althar_kit::js::is_space;

use super::thread::Brief;
use super::words::DICTATED;
use crate::briefs::compact::COMPACT;

/// Where a message goes while an agent works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Disposition {
    /// It waits for the turn running.
    #[default]
    AfterCurrent,
    /// It stops the turn, or, where its agent takes words into one, is said in it.
    InterruptAndContinue,
}

impl Disposition {
    pub fn read(kept: &str) -> Self {
        if kept == "interrupt_and_continue" {
            Self::InterruptAndContinue
        } else {
            Self::AfterCurrent
        }
    }
}

/// One input a turn delivers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub body: String,
    pub disposition: Disposition,
    /// The agent whose turn it was given to reached its usage limit on it, and may have acted on it first.
    pub cut_short: Option<String>,
    /// Images the person sent with it that the agent doesn't get: it doesn't take images, or they aren't kept any more.
    pub withheld: usize,
    /// Files the person sent with it whose copies aren't there any more, as when the task's folder was removed and brought
    /// back.
    pub files_gone: usize,
    /// Some of it was dictated, so the agent is told it may have been misheard.
    pub dictated: bool,
}

/// "an image", or "3 images".
fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        one.to_owned()
    } else {
        format!("{n} {many}")
    }
}

/// An input as its turn says it.
fn told(input: &Said) -> String {
    let mut said = Vec::new();
    if !input.body.is_empty() {
        said.push(input.body.clone());
    }
    // Images it doesn't get are said, so it knows they were there and can ask what they show.
    if input.withheld > 0 {
        let images = count(input.withheld, "an image", "images");
        said.push(format!(
            "(The person sent {images} with this, which Althar couldn't pass on to you.)"
        ));
    }
    if input.files_gone > 0 {
        let files = count(input.files_gone, "a file", "files");
        said.push(format!("(The person sent {files} with this whose copy isn't there any more. Ask for it if you need it.)"));
    }
    // Dictated words are said to be, once, after them: the thread shows the person's words as they are.
    if input.dictated && !input.body.is_empty() {
        said.push(DICTATED.to_owned());
    }
    let body = said.join("\n\n");
    // A delivered turn may have acted: what it was given isn't new, and some of it may be done.
    match &input.cut_short {
        None => body,
        Some(agent) => format!(
            "{agent} was working on this when it reached its usage limit, and may have done some of it \
            already. Check what is done before you carry on.\n\n{body}"
        ),
    }
}

/// What a turn says to the agent: the brief when the session is new, then each input in send order, with one interruption
/// for the whole burst. With no input waiting, a new session is told what to do by the brief's closing. `news` is what
/// Althar tells the agent first, before what was said: what changed while it wasn't speaking.
pub fn prompt_for(inputs: &[Said], brief: Option<&Brief>, news: Option<&str>) -> String {
    let mut said: Vec<String> = brief.map(|brief| brief.text.clone()).into_iter().collect();
    if let Some(brief) = brief.filter(|_| inputs.is_empty()) {
        said.push(brief.closing.clone());
        return said.join("\n\n");
    }
    said.extend(news.map(str::to_owned));
    let parts: Vec<String> = inputs.iter().map(told).collect();
    let interrupts =
        (inputs.iter()).any(|input| input.disposition == Disposition::InterruptAndContinue);
    if interrupts {
        let body = parts.join("\n\n");
        said.push(format!("The person interrupted your last turn to say:\n\n{body}\n\nTake it into account, and carry on \
            with the task."));
    } else {
        said.extend(parts);
    }
    said.join("\n\n")
}

/// What the agent is told in the turn it is at, of what was sent now (`turns::steering`): each input as a turn says it, with
/// word that it comes as the agent works, so it takes it in and goes on rather than starting over.
pub fn steered_for(inputs: &[Said]) -> String {
    let inputs: Vec<String> = inputs.iter().map(told).collect();
    let body = inputs.join("\n\n");
    format!(
        "The person says this as you work:\n\n{body}\n\nTake it into account, and carry on with the task."
    )
}

/// What the person sent with what they asked for: how many of each its lead gets, and how many it can't.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SentWith {
    pub images: usize,
    pub files: usize,
    pub withheld: usize,
    pub gone: usize,
}

/// What a lead's brief says of the images and files the person sent with what they asked for: that they come with it, or that
/// some couldn't. Empty where there were none.
pub fn sent_with_words(sent: SentWith) -> String {
    let given: Vec<String> = [
        (sent.images, "an image", "images"),
        (sent.files, "a file", "files"),
    ]
    .into_iter()
    .filter(|(n, _, _)| *n > 0)
    .map(|(n, one, many)| count(n, one, many))
    .collect();
    let mut said = Vec::new();
    if !given.is_empty() {
        let comes = if sent.images + sent.files == 1 {
            "it comes"
        } else {
            "they come"
        };
        said.push(format!(
            "The person sent {} with what they asked for: {comes} with this message.",
            given.join(" and ")
        ));
    }
    if sent.withheld > 0 {
        let images = count(sent.withheld, "an image", "images");
        said.push(format!("(The person sent {images} with what they asked for, which Althar couldn't pass on to you.)"));
    }
    if sent.gone > 0 {
        let files = count(sent.gone, "a file", "files");
        said.push(format!("(The person sent {files} with what they asked for whose copy isn't there any more. Ask for it if \
            you need it.)"));
    }
    said.join("\n\n")
}

/// What the agent is told for a turn, where a message that starts with `/` would run one of its own commands and Althar sends
/// it only its own (the registry's `commands`): the person's, said as words, so it reads them rather than running them.
/// Althar's own ([`COMPACT`]) goes bare.
pub fn as_told(commands: Option<Commands>, prompt: String) -> String {
    let words = commands == Some(Commands::Althar)
        && prompt != COMPACT
        && prompt.trim_start_matches(is_space).starts_with('/');
    if words {
        format!(
            "The person wrote this, which Althar passes on as words, not as one of your commands:\n\n{prompt}"
        )
    } else {
        prompt
    }
}
