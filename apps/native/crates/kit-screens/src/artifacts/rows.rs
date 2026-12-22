//! An artifact as its row shows it, and which of them show, in what order (`Artifacts.tsx`, `shownRows`, `filtered`).

use althar_kit::foundations::IconName;
use althar_kit_reads::shell::CanvasKind;
use althar_words::words;
use gpui_kit::SharedString;
use serde::Deserialize;

use super::fuzzy::fuzzy;

/// Where an artifact is saved in git: the folder in its repository, and how its last save went.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactSaved {
    pub repository: SharedString,
    pub path: SharedString,
    pub state: SaveState,
}

impl ArtifactSaved {
    pub fn place(&self) -> String {
        format!("{}/{}", self.repository, self.path)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SaveState {
    Saving,
    Saved,
    Failed,
}

/// An artifact as its row shows it. Today every one is a canvas.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactRow {
    pub id: SharedString,
    #[serde(default)]
    pub name: SharedString,
    pub title: SharedString,
    pub kind: CanvasKind,
    /// Its latest version, which is how many it has.
    pub version: f64,
    /// Who made its latest version; empty where that goes without saying, and its card has no line for it.
    #[serde(default)]
    pub by: SharedString,
    /// When, in a few words; and as a time, to sort by.
    pub when: SharedString,
    pub at: SharedString,
    #[serde(default)]
    pub open_comments: f64,
    /// A picture of it as drawn, where there is one: its card shows it, else a drawing of its kind.
    #[serde(default)]
    pub picture: Option<SharedString>,
    #[serde(default)]
    pub saved: Option<ArtifactSaved>,
    /// Its own chat is drawing its first version: it has no version, picture or kind of its own yet.
    #[serde(default)]
    pub drawing: bool,
    /// With drawing: its chat isn't at it, having stopped or failed before publishing.
    #[serde(default)]
    pub stalled: bool,
    /// Its latest version came after you last opened it: new to you.
    #[serde(default)]
    pub fresh: bool,
}

/// What the table sorts by: a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Title,
    Kind,
    Versions,
    Comments,
    By,
    Updated,
}

impl SortKey {
    /// Numbers and times start newest or largest first; words start at A.
    pub fn starts_descending(self) -> bool {
        matches!(self, Self::Versions | Self::Comments | Self::Updated)
    }

    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Kind => "kind",
            Self::Versions => "versions",
            Self::Comments => "comments",
            Self::By => "by",
            Self::Updated => "updated",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub key: SortKey,
    pub descending: bool,
}

/// What Filter keeps: those saved to a repository, those with open comments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ArtifactsFilter {
    pub saved: bool,
    pub commented: bool,
}

impl ArtifactsFilter {
    pub fn count(self) -> usize {
        usize::from(self.saved) + usize::from(self.commented)
    }

    pub fn keeps(self, row: &ArtifactRow) -> bool {
        (!self.saved || row.saved.is_some()) && (!self.commented || row.open_comments > 0.)
    }
}

/// The order the kinds are offered in, where the project has them.
pub const KINDS: [CanvasKind; 7] = [
    CanvasKind::Boards,
    CanvasKind::Html,
    CanvasKind::Markdown,
    CanvasKind::Mermaid,
    CanvasKind::Svg,
    CanvasKind::Picture,
    CanvasKind::File,
];

/// Each kind's glyph, so a column of them is read at a glance.
pub fn glyph_of(kind: CanvasKind) -> IconName {
    match kind {
        CanvasKind::Markdown | CanvasKind::File => IconName::File,
        CanvasKind::Mermaid | CanvasKind::Svg => IconName::Canvas,
        CanvasKind::Picture => IconName::Image,
        CanvasKind::Html => IconName::Globe,
        CanvasKind::Boards => IconName::Boards,
    }
}

/// A kind, by its name.
pub fn kind_name(kind: CanvasKind) -> &'static str {
    let kinds = &words().kit.thread.canvas_kinds;
    match kind {
        CanvasKind::Markdown => kinds.markdown,
        CanvasKind::Mermaid => kinds.mermaid,
        CanvasKind::Svg => kinds.svg,
        CanvasKind::Picture => kinds.picture,
        CanvasKind::File => kinds.file,
        CanvasKind::Html => kinds.html,
        CanvasKind::Boards => kinds.boards,
    }
}

/// A set of a kind, as the kinds' menu names it.
pub fn kinds_name(kind: CanvasKind) -> &'static str {
    let kinds = &words().kit.screens.artifacts.kinds_of;
    match kind {
        CanvasKind::Markdown => kinds.markdown,
        CanvasKind::Mermaid => kinds.mermaid,
        CanvasKind::Svg => kinds.svg,
        CanvasKind::Picture => kinds.picture,
        CanvasKind::File => kinds.file,
        CanvasKind::Html => kinds.html,
        CanvasKind::Boards => kinds.boards,
    }
}

/// The rows shown: of the kind chosen, matching the words fuzzily, in the order asked; or, with `best`, while something is
/// typed, the best match first (the cards, and the matches under the field; the table keeps its columns' order).
pub fn shown_rows(
    rows: &[ArtifactRow],
    kind: Option<CanvasKind>,
    typed: &str,
    sort: Sort,
    best: bool,
) -> Vec<ArtifactRow> {
    let asked = !typed.trim().is_empty();
    let mut found: Vec<(ArtifactRow, f64)> = rows
        .iter()
        .filter(|row| kind.is_none_or(|kind| row.kind == kind))
        .filter_map(|row| {
            let score = match asked {
                true => fuzzy(typed, &row.title, &row.name, &row.by)?.score,
                false => 0.,
            };
            Some((row.clone(), score))
        })
        .collect();
    let compared = |a: &ArtifactRow, b: &ArtifactRow| match sort.key {
        SortKey::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
        SortKey::Kind => kind_name(a.kind).cmp(kind_name(b.kind)),
        SortKey::Versions => a.version.total_cmp(&b.version),
        SortKey::Comments => a.open_comments.total_cmp(&b.open_comments),
        SortKey::By => a.by.to_lowercase().cmp(&b.by.to_lowercase()),
        SortKey::Updated => a.at.cmp(&b.at),
    };
    found.sort_by(|(a, one), (b, two)| {
        if best && asked && one != two {
            return two.total_cmp(one);
        }
        let order = compared(a, b);
        if sort.descending {
            order.reverse()
        } else {
            order
        }
    });
    found.into_iter().map(|(row, _)| row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        id: &'static str,
        title: &'static str,
        kind: CanvasKind,
        at: &'static str,
    ) -> ArtifactRow {
        ArtifactRow {
            id: id.into(),
            name: SharedString::default(),
            title: title.into(),
            kind,
            version: 1.,
            by: SharedString::default(),
            when: SharedString::default(),
            at: at.into(),
            open_comments: 0.,
            picture: None,
            saved: None,
            drawing: false,
            stalled: false,
            fresh: false,
        }
    }

    fn rows() -> Vec<ArtifactRow> {
        vec![
            row(
                "a",
                "Sign-in, three directions",
                CanvasKind::Markdown,
                "2026-11-10T14:32",
            ),
            row(
                "b",
                "How the runtime fits together",
                CanvasKind::Mermaid,
                "2026-11-10T12:20",
            ),
            row(
                "c",
                "Empty states, before and after",
                CanvasKind::Picture,
                "2026-11-09T16:44",
            ),
        ]
    }

    const UPDATED: Sort = Sort {
        key: SortKey::Updated,
        descending: true,
    };

    fn ids(rows: &[ArtifactRow]) -> String {
        rows.iter().map(|row| row.id.to_string()).collect()
    }

    #[test]
    fn shows_the_kind_chosen_in_the_order_asked() {
        let rows = rows();
        assert_eq!(ids(&shown_rows(&rows, None, "", UPDATED, false)), "abc");
        let one = shown_rows(&rows, Some(CanvasKind::Mermaid), "", UPDATED, false);
        assert_eq!(ids(&one), "b");
        let named = Sort {
            key: SortKey::Title,
            descending: false,
        };
        assert_eq!(ids(&shown_rows(&rows, None, "", named, false)), "cba");
    }

    #[test]
    fn puts_the_best_match_first_only_where_asked_to() {
        // "fe": strewn in the first, a word's start in none; "st" starts a word in the third.
        let rows = [
            row("a", "Last steps", CanvasKind::Markdown, "2026-11-10"),
            row("b", "Steps", CanvasKind::Markdown, "2026-11-09"),
        ];
        assert_eq!(ids(&shown_rows(&rows, None, "st", UPDATED, false)), "ab");
        assert_eq!(ids(&shown_rows(&rows, None, "st", UPDATED, true)), "ba");
    }

    #[test]
    fn filters_to_the_saved_and_the_commented() {
        let mut saved = row("a", "One", CanvasKind::Markdown, "2026");
        saved.saved = Some(ArtifactSaved {
            repository: "kiln".into(),
            path: "design/".into(),
            state: SaveState::Saved,
        });
        let filter = |saved, commented| ArtifactsFilter { saved, commented };
        assert!(filter(true, false).keeps(&saved) && !filter(true, true).keeps(&saved));
        assert_eq!(filter(true, true).count(), 2);
    }
}
