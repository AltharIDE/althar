//! Where a pull request in a branch's merge line stands, in the merge line's words (`thread/MergeLine/MergeLine.tsx`'s
//! `mergeLineText`), moved down from the thread area so the composer's merging pill says it as the line does
//! (`layers.js`).

use althar_words::{types::MergeLineText, words};

/// Where a pull request in the merge line stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeLineState {
    Waiting,
    Checks,
    Queued,
    Merging,
    Merged,
    SentBack,
    Conflict,
}

/// The merge line's words, unless a consumer gives its own.
pub fn merge_line_text() -> &'static MergeLineText {
    &words().kit.thread.merge_line
}

impl MergeLineState {
    /// Where it stands, in the merge line's words.
    pub fn text(self, t: &MergeLineText) -> &'static str {
        match self {
            MergeLineState::Waiting => t.state.waiting,
            MergeLineState::Checks => t.state.checks,
            MergeLineState::Queued => t.state.queued,
            MergeLineState::Merging => t.state.merging,
            MergeLineState::Merged => t.state.merged,
            MergeLineState::SentBack => t.state.sent_back,
            MergeLineState::Conflict => t.state.conflict,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MergeLineState, merge_line_text};

    #[test]
    fn reads_a_state_as_data_names_it_and_says_it() {
        let state: MergeLineState = serde_json::from_str(r#""sent_back""#).unwrap();
        assert_eq!(state, MergeLineState::SentBack);
        assert_eq!(
            state.text(merge_line_text()),
            merge_line_text().state.sent_back
        );
    }
}
