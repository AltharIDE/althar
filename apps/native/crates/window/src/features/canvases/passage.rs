//! What of a document in a canvas's panel is selected, as a comment says it is on it (`CanvasHost.tsx`, `selectionIn`).

use althar_kit::text::selection::Said;

use super::model::Passage;

/// The most of the words selected a comment says it is on, as JavaScript counts them.
const LONGEST_SELECTION: usize = 240;

/// What of a document is selected (`selectionIn`): its words, a space where any white space was, cut where there are many,
/// and the nearest heading before them, or the one they start in.
pub fn passage_in(selected: &str, page: &[Said]) -> Option<Passage> {
    let mut text = selected.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return None;
    }
    if text.encode_utf16().count() > LONGEST_SELECTION {
        let mut long = 0;
        text = (text.chars())
            .take_while(|letter| {
                long += letter.len_utf16();
                long < LONGEST_SELECTION
            })
            .chain(['…'])
            .collect();
    }
    fn said(all: &[Said], words: &mut String) {
        for one in all {
            match one {
                Said::Element { children, .. } => said(children, words),
                Said::Words { text, .. } => words.push_str(text),
            }
        }
    }
    /// Reads on to where the selection starts: whether it was there.
    fn heading_of(all: &[Said], heading: &mut Option<String>) -> bool {
        all.iter().any(|one| match one {
            Said::Element { standing, children } => {
                if matches!(&*standing.tag, "h1" | "h2" | "h3" | "h4") {
                    let mut words = String::new();
                    said(children, &mut words);
                    *heading = Some(words.trim().to_owned());
                }
                heading_of(children, heading)
            }
            Said::Words { selected, .. } => selected.as_ref().is_some_and(|it| !it.is_empty()),
        })
    }
    let mut heading = None;
    heading_of(page, &mut heading);
    Some(Passage { text, heading })
}

#[cfg(test)]
mod tests {
    use althar_kit::text::selection::Standing;

    use super::*;

    /// A comment on words selected in a document says them on one line, cut where there are many, and the heading they are
    /// under (`selectionIn`).
    #[test]
    fn words_selected_in_a_document_are_a_passage_under_their_heading() {
        let element = |key: u32, tag: &str, children: Vec<Said>| Said::Element {
            standing: Standing {
                key: (0, key),
                tag: tag.to_owned().into(),
                attrs: Vec::new(),
            },
            children,
        };
        let words = |text: &str, selected: Option<std::ops::Range<usize>>| Said::Words {
            text: text.to_owned().into(),
            selected,
            run: 0,
        };
        let page = |under: Option<std::ops::Range<usize>>, late: Option<std::ops::Range<usize>>| {
            vec![
                element(1, "p", vec![words("Before any.", None)]),
                element(
                    2,
                    "h2",
                    vec![
                        words("A, ", None),
                        element(3, "b", vec![words("one", None)]),
                    ],
                ),
                element(4, "p", vec![words("Under A.", under)]),
                element(5, "h2", vec![words("B, split", late.clone())]),
                element(6, "p", vec![words("Under B.", late)]),
            ]
        };
        let under = passage_in("Under\n  A.", &page(Some(0..8), None)).unwrap();
        assert_eq!(
            (under.text.as_str(), under.heading.as_deref()),
            ("Under A.", Some("A, one"))
        );
        // Started in a heading, it is under that one.
        let late = passage_in("B, split\nUnder B.", &page(None, Some(0..8))).unwrap();
        assert_eq!(late.heading.as_deref(), Some("B, split"));
        assert_eq!(passage_in(" \n ", &page(None, None)), None);
        let long = passage_in(&"é".repeat(400), &[]).unwrap();
        assert_eq!((long.text.chars().count(), long.heading), (240, None));
        assert!(long.text.ends_with('…'));
    }
}
