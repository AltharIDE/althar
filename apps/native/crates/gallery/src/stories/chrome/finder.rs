//! `chrome/Finder`: `<Finder results searching? query? defaultQuery? onQueryChange? onOpen onClose text? />`, and its
//! stories' `Example`: the finder behind the button that opens it, searching as you type.

use althar_kit::primitives::Button;
use althar_kit_chrome::finder::{Finder, FinderProps, FinderWords, FoundRow};
use gpui_kit::{
    AnyElement, App, IntoElement, ParentElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};

use crate::{
    data::Data,
    tree::{Props, Registry},
};

pub fn register(registry: &mut Registry) {
    registry.component("src/chrome/Finder/Finder.tsx", "Finder", finder);
    registry.local("src/chrome/Finder/Finder.stories.tsx", "Example", example);
}

thread_local! {
    static DATA: Data = Data::new();
}

/// Kestrel's tasks as a consumer would search them: by the words in their titles and in what matched.
fn search(props: &Props, query: &str) -> Vec<FoundRow> {
    let rows = |name: &str| -> Vec<FoundRow> {
        let value = DATA
            .with(|data| data.fixture(&format!("home/finder#/{name}")))
            .expect("the finder's fixtures are exported");
        Props::new(&value, props.scope().clone()).de()
    };
    let recent = rows("RECENT");
    if query.trim().is_empty() {
        return recent;
    }
    let mut all = rows("RETRY");
    for row in recent {
        if all.iter().all(|one| one.id != row.id) {
            all.push(row);
        }
    }
    let words: Vec<String> = (query.to_lowercase().split_whitespace())
        .map(str::to_owned)
        .collect();
    all.retain(|row| {
        let matched: String = (row.matched.iter().flatten())
            .map(|part| part.text.as_str())
            .collect();
        let said = format!(
            "{} {matched} {}",
            row.title,
            row.pull_request.as_deref().unwrap_or_default()
        )
        .to_lowercase();
        words.iter().all(|word| said.contains(word))
    });
    all
}

fn example(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let first = props.get::<bool>("startOpen").unwrap_or(true);
    let open = window.use_keyed_state((id.clone(), "open"), cx, move |_, _| first);
    let query = window.use_keyed_state((id.clone(), "query"), cx, |_, _| String::new());
    let opened = props.mock("onOpen");
    let kept = window.use_keyed_state((id.clone(), "opener focus"), cx, |_, cx| cx.focus_handle());
    let opener = kept.read(cx).clone();
    let (press, pick, close, typed) = (open.clone(), open.clone(), open.clone(), query.clone());
    let set = |open: &gpui_kit::Entity<bool>, to: bool, window: &mut Window, cx: &mut App| {
        open.update(cx, |open, _| *open = to);
        window.refresh();
    };
    div()
        // The web's button is inline in its block: as wide as its words.
        .flex()
        .items_start()
        .child(
            Button::new((id.clone(), "opener"), "Find a task")
                .track_focus(&opener)
                .on_click(move |_, window, cx| set(&press, true, window, cx)),
        )
        .when(*open.read(cx), |example| {
            let of = FinderProps {
                results: Some(search(props, query.read(cx))),
                ..FinderProps::default()
            };
            let finder = Finder::new(
                (id, "finder"),
                move |task, window, cx| {
                    opened.call(task);
                    set(&pick, false, window, cx);
                },
                move |window, cx| {
                    set(&close, false, window, cx);
                    // Focus goes back to what had it, which the native finder leaves to its consumer.
                    window.focus(&opener, cx);
                },
            )
            .props(of)
            .on_query_change(move |words, window, cx| {
                typed.update(cx, |query, _| *query = words.to_owned());
                window.refresh();
            })
            .text(FinderWords {
                search: Some("Find a task in kestrel".into()),
                count: None,
            });
            example.child(finder)
        })
        .into_any_element()
}

fn finder(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let of: FinderProps = props.de();
    let open = props.handler("onOpen");
    let close = props.handler("onClose");
    let mut finder = Finder::new(
        props.id(),
        move |id, _, _| {
            if let Some(open) = &open {
                open.call(id);
            }
        },
        move |_, _| {
            if let Some(close) = &close {
                close.call(());
            }
        },
    )
    .props(of);
    if let Some(text) = props.at("text") {
        finder = finder.text(FinderWords {
            search: text.get::<String>("search").map(Into::into),
            count: None,
        });
    }
    finder.into_any_element()
}
