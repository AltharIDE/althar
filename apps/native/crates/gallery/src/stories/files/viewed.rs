//! `src/fixtures/files/viewed.ts`: files as the viewer's readers open them, for its stories: pages drawn as their lines,
//! so a story needs no file and no library behind it.

use std::{cell::Cell, rc::Rc};

use althar_kit_files::{
    NotebookCell, NotebookOutput, OpenTable, PageLink, PageSize, Pages, Progress, Readers, Reading,
    Sheet, TextSpan, Trouble, Workbook,
};

/// The line that is a link.
const TERMS: &str = "The terms are on example.com.";

const LINES: [&[&str]; 3] = [
    &[
        "Refund limits",
        "Partners share one refund budget of 500 a minute.",
        "Past it, a refund waits for the next minute and is tried again.",
        TERMS,
    ],
    &[
        "Who decides",
        "A partner’s own limit stands where it is lower.",
        "Changes to a limit take effect at once.",
    ],
    &[
        "What a partner sees",
        "A refund that waits says so, with when it will be tried.",
        "Nothing is lost: each is tried until it is done.",
    ],
];

fn span_of(page: &[&str], index: usize, size: &PageSize) -> TextSpan {
    let text = page[index];
    TextSpan {
        text: text.to_owned(),
        left: 0.1,
        top: (60.
            + if index == 0 {
                0.
            } else {
                24. + index as f32 * 26.
            })
            / size.height,
        size: (if index == 0 { 24. } else { 13. }) / size.width,
        link: (text == TERMS).then(|| PageLink::External("https://example.com/terms".to_owned())),
    }
}

fn pages_of(size: PageSize, notes: Option<&str>) -> Rc<Pages> {
    let sizes = (0..LINES.len())
        .map(|index| PageSize {
            notes: if index == 0 {
                notes.map(str::to_owned)
            } else {
                None
            },
            ..size.clone()
        })
        .collect();
    let text = LINES
        .iter()
        .map(|page| (0..page.len()).map(|at| span_of(page, at, &size)).collect())
        .collect();
    Rc::new(Pages { sizes, text })
}

fn notebook() -> althar_kit_files::Notebook {
    althar_kit_files::Notebook {
        language: "python".to_owned(),
        cells: vec![
            NotebookCell::Markdown(
                "# Refunds by partner\n\nOne week of refunds, by the partner who asked for them."
                    .to_owned(),
            ),
            NotebookCell::Code {
                count: Some(1),
                text: "import pandas as pd\n\nrefunds = pd.read_csv('refunds.csv')\nrefunds.groupby('partner').sum()".to_owned(),
                outputs: vec![NotebookOutput::Table {
                    head: vec!["partner".to_owned(), "amount".to_owned()],
                    rows: vec![
                        vec!["Globex".to_owned(), "1,204.50".to_owned()],
                        vec!["Initech".to_owned(), "311.00".to_owned()],
                    ],
                }],
            },
            NotebookCell::Code {
                count: Some(2),
                text: "print(refunds.total())".to_owned(),
                outputs: vec![NotebookOutput::Error {
                    name: "AttributeError".to_owned(),
                    message: "'DataFrame' object has no attribute 'total'".to_owned(),
                    trace: "AttributeError: 'DataFrame' object has no attribute 'total'".to_owned(),
                }],
            },
            NotebookCell::Code {
                count: None,
                text: "# Not run yet".to_owned(),
                outputs: Vec::new(),
            },
        ],
    }
}

fn table() -> OpenTable {
    OpenTable {
        head: ["day", "partner", "refunds", "amount"]
            .iter()
            .map(|word| (*word).to_owned())
            .collect(),
        rows: (0..24)
            .map(|index| {
                vec![
                    format!("2026-11-{:02}", index + 1),
                    ["Globex", "Initech", "Umbrella"][index % 3].to_owned(),
                    (3 + (index * 7) % 11).to_string(),
                    format!("{:.2}", 40. + index as f32 * 12.5),
                ]
            })
            .collect(),
    }
}

fn workbook() -> Workbook {
    let table = table();
    let rows: Vec<Vec<String>> = std::iter::once(table.head.clone())
        .chain(table.rows.iter().cloned())
        .collect();
    Workbook {
        sheets: ["Refunds", "Partners", "Limits"]
            .iter()
            .map(|name| Sheet {
                name: (*name).to_owned(),
                rows: rows.clone(),
            })
            .collect(),
    }
}

/// How many frames a file takes to open: the web's viewer loads the view of each kind as the first file of it opens.
const OPENS_IN: u32 = 1;

/// A reader that answers with this, once it has been asked for `OPENS_IN` frames.
fn opening<T: Clone + 'static>(value: T) -> althar_kit_files::Reader<T> {
    let asked = Rc::new(Cell::new(0));
    Rc::new(move |_, _| {
        asked.set(asked.get() + 1);
        if asked.get() < OPENS_IN {
            Reading::Coming
        } else {
            Reading::Ready(value.clone())
        }
    })
}

/// Readers that open the files above, whatever they are asked for.
pub fn viewed() -> Readers {
    let letter = pages_of(PageSize::new(612., 792.), None);
    let plan = pages_of(
        PageSize::new(720., 405.),
        Some("Start with what changes for a partner."),
    );
    Readers {
        pdf: opening(letter.clone()),
        word: opening(letter),
        slides: opening(plan),
        sheet: opening(Rc::new(workbook())),
        notebook: opening(Rc::new(notebook())),
        table: opening(Rc::new(table())),
    }
}

/// The web's `chart`: a drawing of bars, as its own address.
fn chart(bars: &[u32]) -> String {
    let bars: String = (bars.iter().enumerate())
        .map(|(at, bar)| {
            let (x, y) = (40 + at * 82, 240 - bar);
            format!(r##"<rect x="{x}" y="{y}" width="54" height="{bar}" fill="#b8652f"/>"##)
        })
        .collect();
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="480" height="280"><rect width="480" height="280" fill="#f6f2ea"/>{bars}</svg>"##
    );
    format!(
        "data:image/svg+xml,{}",
        svg.replace('%', "%25").replace('#', "%23")
    )
}

/// The notebook whose cells print what the other's don't (`PRINTED`).
fn printed() -> althar_kit_files::Notebook {
    let text = |text: &str, stderr| NotebookOutput::Text {
        text: text.to_owned(),
        stderr,
    };
    althar_kit_files::Notebook {
        language: "python".to_owned(),
        cells: vec![
            NotebookCell::Raw("Kept as it is: refunds.csv, exported on 1 December.".to_owned()),
            NotebookCell::Code {
                count: Some(1),
                text: "refunds.plot.bar()".to_owned(),
                outputs: vec![
                    text("24 days read\n", false),
                    text("UserWarning: 2 rows have no partner\n", true),
                    NotebookOutput::Picture {
                        url: chart(&[60, 110, 90, 170, 200]),
                        alt: "Refunds by day".to_owned(),
                    },
                ],
            },
            NotebookCell::Code {
                count: Some(2),
                text: "Markdown(summary)".to_owned(),
                outputs: vec![NotebookOutput::Markdown(
                    "**Globex** asked for the most, *1,204.50* in all.".to_owned(),
                )],
            },
        ],
    }
}

/// Readers of files with nothing in them (`emptyReaders`).
fn empty() -> Readers {
    Readers {
        notebook: opening(Rc::new(althar_kit_files::Notebook {
            language: "python".to_owned(),
            cells: Vec::new(),
        })),
        table: opening(Rc::new(OpenTable {
            head: Vec::new(),
            rows: Vec::new(),
        })),
        sheet: opening(Rc::new(Workbook { sheets: Vec::new() })),
        ..viewed()
    }
}

/// The readers a story gives: a story that opens nothing says why by its own name.
pub fn readers_of(story: &str) -> Readers {
    if story.contains("--notebook-outputs") {
        Readers {
            notebook: opening(Rc::new(printed())),
            ..viewed()
        }
    } else if story.ends_with("-empty") {
        empty()
    } else if story.ends_with("--opening-large") {
        Readers {
            sheet: Rc::new(|_, _| {
                Reading::Pending(Some(Progress {
                    read: 12_400_000.,
                    total: 48_900_000.,
                }))
            }),
            ..Readers::slow()
        }
    } else if story.ends_with("--opening") {
        Readers::slow()
    } else if story.contains("--damaged") {
        Readers::troubled(Trouble::Damaged)
    } else if story.contains("--wrong-password") {
        Readers::troubled(Trouble::WrongPassword)
    } else if story.contains("--locked") {
        Readers::troubled(Trouble::Password)
    } else {
        viewed()
    }
}
