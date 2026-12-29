//! A turn's last message carries everything the person needs (packages/runtime/src/store/threads/lastMessage.ts; ADR-099).
//! What an agent says along the way folds under "Worked for…", and only its last message stands open: a lead's last message,
//! or its report where it writes nothing after it; the coordinator's answer; a reviewer's report. So each role is told
//! plainly to put all of it there, never "see above"; and, as the agents don't always do as they're told, a lead whose turn
//! ends with what stands open only pointing back at what folded is told once to say it again in full.

use althar_kit::js::{self, patterns};

/// What every lead is told of its last message: it is what the person reads.
pub const LAST_MESSAGE_LEAD: &str = "Everything you say before your last message folds out of sight under \"Worked for…\": the person reads your last message, and nothing said before it unless they open the fold. So your last message must stand on its own, with everything they need from it in full: the whole proposal, every question, your findings, the decisions you need from them, and what was built or not. Never write \"see above\" or \"the proposal above\", or point at anything said earlier in the turn: say it again there, in full. Progress lines along the way are fine; they fold. Where you write nothing after your finish_step report, the report is what stays open, so it carries all of that; where you write after it, your last message stays open instead, and must.";

/// What a review task's lead is told: its draft's card stays open beside its last message.
pub const LAST_MESSAGE_REVIEWING: &str = "Everything you say before your last message folds out of sight under \"Worked for…\": the person reads your last message and the draft's card. So your last message must stand on its own, with what you found and anything you need from the person in full. Never write \"see above\", or point at anything said earlier in the turn. Progress lines along the way are fine; they fold.";

/// What a reviewer is told: the person reads its report, not what it said on the way.
pub const LAST_MESSAGE_REVIEWER: &str = "What you say along the way folds out of sight: the person and the lead read your report_review. So its summary and findings must stand on their own, every finding in full. Never write \"see above\", or point at anything said earlier in your turn.";

/// What the coordinator is told of its answer.
pub const LAST_MESSAGE_COORDINATOR: &str = "Everything you say before your last message folds out of sight under \"Worked for…\": the person reads your last message. So it must stand on its own, with everything they need from it in full: what you found, a proposal, every question, and the decisions you need from them. Never write \"see above\", or point at anything said earlier in your turn: say it again there. Progress lines along the way are fine; they fold. Cards Althar shows, a task or an issue draft, stay open, so you needn't repeat what they show.";

/// How a restatement asked for starts, to know a turn that answers one.
pub const RESTATE_START: &str = "Your last message points back at what you said earlier";

/// What a lead is told, once, when what stands open of its turn only points back at what folded.
pub fn restate_words(pointing: &str) -> String {
    format!(
        "{RESTATE_START} (\"{pointing}\"), and that is folded out of sight: the person reads only your last message, or your report where you wrote nothing after it. Write your last message again so it stands on its own: everything the person needs from it in full, the proposal, every question, your findings, the decisions you need from them, and what was built or not, without pointing at anything said earlier. Don't call finish_step again for this."
    )
}

// Words that refer back to earlier text in a turn. "above" counts only where it isn't a place on a page ("above the
// composer").
patterns! {
    SEEN_ABOVE = any_case(r"\b(?:see|seen|posted|shown|listed|outlined|described|written|wrote|detailed|given|laid out|set out|proposed|mentioned|noted|summari[sz]ed|explained|stated|said|shared|quoted|as)\s+(?:just\s+|right\s+)?above\b");
    /// Where the second starts: `THE_ABOVE` reads the words after it.
    THE = any_case(r"\b(?:the|my|these|those|this|that)\s");
    THE_FIRST = any_case(r"^(?:the|my|these|those|this|that)\s+");
    A_WORD = new(r"^[\w'-]+\s+");
    ABOVE = any_case(r"^above\b");
    A_PLACE = any_case(r"^\s+(?:the|a|an|its|their|his|her|it|this|that|these|those|all|any|each|every|or|and|\d)\b");
    IS_ABOVE = any_case(r"\b(?:is|are|stands?|sits?)\s+(?:all\s+|just\s+|right\s+|up\s+)?above(?:\s*[.,;:!?)]|\s*$|\s*[\n\r\u{2028}\u{2029}])");
    ABOVE_IN = any_case(r"\b(?:above|earlier|before)\s+in\s+(?:the|this|my)\s+(?:thread|turn|conversation|chat|trail|message)\b");
    IN_THE_THREAD = any_case(r"\b(?:posted|said|wrote|written|shared|listed|laid out|set out|left)\s+(?:it\s+|them\s+)?(?:in|on)\s+the\s+(?:thread|trail)\b");
    SAID_EARLIER = any_case(r"\b(?:posted|written|given|shared|listed|laid out|set out|sent|said)\s+earlier\b");
    MY_EARLIER = any_case(r"\b(?:my|the)\s+(?:previous|earlier|prior)\s+(?:message|reply|post|comment)\b");
    SCROLL_UP = any_case(r"\bscroll\s+(?:back\s+)?up\b");
    AS_I_SAID = any_case(r"\b(?:as\s+)?(?:i|we)\s+(?:said|wrote|posted|mentioned|noted|listed|laid out|set out|proposed)\s+(?:earlier|before|above)\b");
    FENCED = new(r"```[\s\S]*?(?:```|$)");
    TILDED = new(r"~~~[\s\S]*?(?:~~~|$)");
    CODE = new(r"`[^`\n]*`");
    QUOTED = new("\"[^\"\\n]*\"|“[^”\\n]*”");
    QUOTED_LINE = by_lines(r"^\s*>.*");
}

/// "the proposal above", at most four words between, where "above" isn't a place on a page:
/// `/\b(?:the|my|…)\s+(?:[\w'-]+\s+){0,4}above\b(?!\s+(?:the|a|…)\b)/i`, which looks ahead as these patterns can't.
fn the_above(text: &str) -> Option<&str> {
    let mut from = 0;
    loop {
        let rest = text.get(from..)?;
        // A word's edge is read in the whole text, so a start is looked for in what is left of it from an edge.
        let (at, _) = THE.find(rest)?;
        let start = from + at;
        let whole = text.get(start..)?;
        let (_, first) = THE_FIRST.find(whole)?;
        let mut ends = vec![first];
        while ends.len() <= 4 {
            let last = ends.last().copied().unwrap_or(first);
            match whole.get(last..).and_then(|rest| A_WORD.find(rest)) {
                Some((_, word)) => ends.push(last + word),
                None => break,
            }
        }
        // As many words as there may be first, as a pattern takes them.
        for end in ends.into_iter().rev() {
            let after = whole.get(end..).unwrap_or_default();
            let Some((_, above)) = ABOVE.find(after) else {
                continue;
            };
            if !after.get(above..).is_some_and(|rest| A_PLACE.test(rest)) {
                return whole.get(..end + above);
            }
        }
        from = start + 1;
    }
}

/// Text as read for pointing words: code and quotations are what it is about, not where it points.
fn prose(text: &str) -> String {
    [&FENCED, &TILDED, &CODE, &QUOTED, &QUOTED_LINE]
        .into_iter()
        .fold(text.to_owned(), |text, pattern| {
            pattern.replace_all(&text, " ")
        })
}

/// The words with which a message points back at earlier text; none where it doesn't.
pub fn points_back(text: &str) -> Option<String> {
    let read = prose(text);
    let found = |pattern: &js::Pattern| pattern.exec::<1>(&read).and_then(|[found]| found);
    let after = || {
        let patterns = [
            &IS_ABOVE,
            &ABOVE_IN,
            &IN_THE_THREAD,
            &SAID_EARLIER,
            &MY_EARLIER,
            &SCROLL_UP,
            &AS_I_SAID,
        ];
        patterns.into_iter().find_map(|pattern| found(pattern))
    };
    let words = found(&SEEN_ABOVE)
        .or_else(|| the_above(&read))
        .or_else(after);
    words.map(|words| js::trim(words).to_owned())
}

/// What may stand open of a lead's round: what it said, or a report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoundItem<'a> {
    /// A report, rather than a message.
    pub report: bool,
    pub text: &'a str,
    /// It was written in the turn that just ended.
    pub this_turn: bool,
}

/// Whether what stands open of a lead's round, its items in order, only points back at what folded, and with which words:
/// its last message, or its report where nothing follows it, written in the turn that just ended, after something said
/// earlier in the round that it may mean. Only one shorter than what was said before it stands in for it: a long one is what
/// the person reads, whatever words it uses on the way (a brief it quotes, a full report that says "as noted above").
pub fn to_restate(round: &[RoundItem<'_>]) -> Option<String> {
    let length = |item: &RoundItem<'_>| js::length(js::trim(item.text));
    let open = round.iter().rposition(|item| length(item) > 0)?;
    let (before, last) = (round.get(..open)?, round.get(open)?);
    let said = before.iter().filter(|item| !item.report).map(length);
    let longest = said.max().unwrap_or_default();
    if !last.this_turn || length(last) >= longest {
        return None;
    }
    points_back(last.text)
}
