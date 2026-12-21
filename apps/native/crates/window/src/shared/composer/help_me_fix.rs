//! "Help me fix it" on a failed run's card (the renderer's `shared/composer/helpMeFix.ts`): a prompt in the thread's
//! composer, never sent, with the end of what the run printed in it (the agent can't read a run's console itself). Where
//! nothing is written, nothing is attached and the agent is free, it is the composer's suggestion, in grey, for Tab to
//! take; where anything of that is so (a suggestion isn't shown then), it goes under the words on a new line. The
//! composer takes focus at once; the prompt follows as soon as the output is read, a local file.

use althar_words::args::AppConversationHelpMeFixPromptRun;
use althar_words::words;

use super::drafts::{Drafts, Listening};
use crate::model::{Scope, State};

/// How a failed run ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ended {
    pub code: Option<f64>,
    /// The last line it printed, where known.
    pub last: Option<String>,
}

/// A failed run, as far as its help needs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fix {
    pub name: Option<String>,
    pub command: String,
    pub ended: Option<Ended>,
}

/// How much of the end of the output goes in the prompt.
const LINES: usize = 40;
const CHARS: usize = 4_000;

/// The end of what a run printed, cut to what a prompt can hold.
pub fn tail_of(text: &str) -> String {
    let lines: Vec<&str> = text.trim_end().split('\n').collect();
    let end = lines[lines.len().saturating_sub(LINES)..].join("\n");
    let length = end.chars().count();
    if length > CHARS {
        let kept: String = end.chars().skip(length - CHARS).collect();
        format!("…{kept}")
    } else {
        end
    }
}

/// The prompt, naming the run and how it ended, with the end of its output where there is one.
pub fn help_prompt(run: &Fix, tail: Option<&str>) -> String {
    let name = run.name.as_deref().filter(|name| *name != run.command);
    let tail = tail.filter(|tail| !tail.trim().is_empty());
    words()
        .app
        .conversation
        .help_me_fix
        .prompt(&AppConversationHelpMeFixPromptRun {
            name,
            command: &run.command,
            code: run.ended.as_ref().and_then(|ended| ended.code),
            tail,
            last: run.ended.as_ref().and_then(|ended| ended.last.as_deref()),
        })
}

/// What a composer's Help me fix it holds: the suggestion for Tab, where it is one.
pub struct HelpMeFix {
    key: String,
    drafts: Drafts,
    suggestion: State<Option<String>>,
    /// Taken, or written over: it is no longer suggested.
    _hearing: Listening,
}

impl HelpMeFix {
    pub fn new(key: &str, drafts: &Drafts, scope: &Scope) -> HelpMeFix {
        let suggestion: State<Option<String>> = State::new(None, scope);
        let (heard, kept) = (drafts.clone(), suggestion.clone());
        let key_heard = key.to_owned();
        let hearing = drafts.subscribe(key, move || {
            if !heard.text(&key_heard).trim().is_empty() {
                kept.update_if(|now| now.take().is_some());
            }
        });
        HelpMeFix {
            key: key.to_owned(),
            drafts: drafts.clone(),
            suggestion,
            _hearing: hearing,
        }
    }

    /// The prompt suggested for Tab, grey in the composer.
    pub fn suggestion(&self) -> Option<String> {
        self.suggestion.cloned()
    }

    /// Where the composer shows no suggestion (words, an image or file, a working agent), it goes into the words.
    fn place(&self, prompt: &str, busy: bool) {
        let now = self.drafts.draft_of(&self.key);
        if now.text.trim().is_empty() && now.images.is_empty() && now.files.is_empty() && !busy {
            self.suggestion.set(Some(prompt.to_owned()));
        } else {
            self.drafts.set_text(&self.key, |text| {
                if text.trim().is_empty() {
                    prompt.to_owned()
                } else {
                    format!("{}\n{prompt}", text.trim_end())
                }
            });
        }
    }

    /// The person asked for help with `run`, its output read as `output` says (`None` where it can't be read), the agent
    /// `busy` or not. The composer is asked for the focus at once.
    pub fn help(&self, run: &Fix, output: Result<Option<String>, ()>, busy: bool) {
        self.drafts.focus_draft(&self.key, None);
        match output {
            Ok(text) => self.place(
                &help_prompt(run, text.as_deref().map(tail_of).as_deref()),
                busy,
            ),
            Err(()) => self.place(&help_prompt(run, None), busy),
        }
    }
}
