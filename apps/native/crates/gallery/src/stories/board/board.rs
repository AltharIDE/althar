//! `board/Board`: `<Board label folds? defaultFolds? onFoldsChange?>` of `<BoardColumn lane count filled? shelves?
//! order? lead? empty? headingLevel?>`, and `<BoardEmpty>` and `<BoardDivider>`.

use std::rc::Rc;

use althar_kit::foundations::vocabulary::BoardLane;
use althar_kit_board::{
    Board, BoardColumn, BoardFolds, KeptRow, KeptRowProps, LaneChoice, LaneCount, LaneOrder,
    LaneShelf, board_divider, board_empty, board_list,
};
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, SharedString, Window, div};

use crate::tree::{Props, Registry};

const MODULE: &str = "src/board/Board/Board.tsx";

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "Board", board);
    registry.component(MODULE, "BoardColumn", column);
    registry.component(MODULE, "BoardEmpty", empty);
    registry.component(MODULE, "BoardDivider", divider);
    register_local(registry);
    register_up_next(registry);
}

fn board(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    // Its lanes, counted from its columns, as the web's board reads its children's props.
    let lanes = props
        .nodes("children")
        .iter()
        .filter(|node| node.is(MODULE, "BoardColumn"))
        .filter_map(|node| node.props())
        .filter_map(|column| {
            Some(LaneCount {
                lane: column.get::<BoardLane>("lane")?,
                count: column.get::<u32>("count").unwrap_or(0),
                filled: column.get::<bool>("filled"),
            })
        })
        .collect();
    let mut board = Board::new(props.id(), props.text("label"), lanes, props.children());
    if let Some(folds) = props.get::<BoardFolds>("folds") {
        board = board.folds(folds);
    }
    if let Some(folds) = props.get::<BoardFolds>("defaultFolds") {
        board = board.default_folds(folds);
    }
    if let Some(narrowest) = props.var("--lane-min").and_then(|min| props.css_px(&min)) {
        board = board.narrowest(narrowest);
    }
    if let Some(on) = props.handler("onFoldsChange") {
        board = board.on_folds_change(move |folds, _, _| {
            on.call(serde_json::json!({
                "collapsed": folds.collapsed.iter().map(|lane| lane.as_str()).collect::<Vec<_>>(),
                "opened": folds.opened.iter().map(|lane| lane.as_str()).collect::<Vec<_>>(),
            }))
        });
    }
    if let Some(on) = props.handler("onPointerLane") {
        board = board.on_pointer_lane(move |lane, _, _| on.call(lane.map(BoardLane::as_str)));
    }
    board.into_any_element()
}

/// A lane's choice in its head, from its props.
fn choice<T: serde::de::DeserializeOwned>(props: &Props, key: &str) -> Option<LaneChoice<T>> {
    let at = props.at(key)?;
    let on = at.handler("onChange");
    Some(LaneChoice {
        label: at.text("label"),
        options: at.get("options").unwrap_or_default(),
        value: at.text("value"),
        on_change: Rc::new(move |value: SharedString, _: &mut Window, _: &mut App| {
            if let Some(on) = &on {
                on.call(value.to_string());
            }
        }),
    })
}

/// The rows `Finishing` puts on its Kept shelf, which its first render doesn't show.
fn kept_rows(id: &gpui_kit::ElementId) -> AnyElement {
    let at = |key: &'static str| gpui_kit::ElementId::from((id.clone(), key));
    let row = |key: &'static str, title: &'static str, when: &'static str| {
        let given = KeptRowProps {
            title: title.into(),
            at: when.into(),
            ..KeptRowProps::default()
        };
        KeptRow::new(at(key), given)
            .on_open(|_, _| {})
            .on_done(|_, _| {})
            .into_any_element()
    };
    let rows = [
        row(
            "kept-links",
            "Prototype: link cards that belong to their messages",
            "kept 2d ago",
        ),
        row(
            "kept-limits",
            "Spike: can Althar read Codex’s rate limits",
            "kept 5h ago",
        ),
    ];
    board_list(&at("kept-list"), rows).into_any_element()
}

fn column(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let lane = props
        .get::<BoardLane>("lane")
        .expect("a BoardColumn has its lane");
    let mut column = BoardColumn::new(props.id(), lane, props.get::<u32>("count").unwrap_or(0))
        .children(props.children());
    if let Some(filled) = props.get::<bool>("filled") {
        column = column.filled(filled);
    }
    if let Some(mut shelves) = choice::<LaneShelf>(props, "shelves") {
        // `Finishing` keeps the shelf shown, and draws each one's rows.
        if props.story() == "board-board--finished" {
            let first = shelves.value.clone();
            let shelf = window.use_keyed_state((props.id(), "shelf"), cx, move |_, _| first);
            shelves.value = shelf.read(cx).clone();
            if shelves.value == "kept" {
                column = column.children([kept_rows(&props.id())]);
            }
            shelves.on_change = Rc::new(move |value, window, cx| {
                shelf.update(cx, |shelf, _| *shelf = value);
                window.refresh();
            });
        }
        column = column.shelves(shelves);
    }
    if let Some(order) = choice::<LaneOrder>(props, "order") {
        column = column.order(order);
    }
    if let Some(lead) = props.node("lead") {
        column = column.lead(lead);
    }
    // An empty box of the board's own words: its parts, centred in the box.
    let parts = props
        .nodes("empty")
        .first()
        .filter(|node| node.is(MODULE, "BoardEmpty"))
        .and_then(|node| node.props())
        .map(|empty| {
            let how = empty
                .str("children")
                .map(|how| SharedString::from(how.to_owned()));
            board_empty(empty.text("title"), how, empty.node("action"))
        });
    match parts {
        Some(parts) => column = column.empty_parts(parts),
        None => {
            if let Some(empty) = props.node("empty") {
                column = column.empty(empty);
            }
        }
    }
    if let Some(level) = props.get::<usize>("headingLevel") {
        column = column.heading_level(level);
    }
    column.into_any_element()
}

fn empty(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let how = props
        .str("children")
        .map(|how| SharedString::from(how.to_owned()));
    let parts = board_empty(props.text("title"), how, props.node("action"));
    althar_kit::css::El::new()
        .style("display", "contents")
        .children(parts)
        .into_any_element()
}

fn divider(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let label = match props.str("children") {
        Some(words) => althar_kit::css::El::new().text(words.to_owned()),
        None => althar_kit::css::El::new().element(div().children(props.children())),
    };
    board_divider(label, props.node("end"), props.bool("whole")).into_any_element()
}

/// The stories' own `Kestrel`: Kestrel's board from the work fixtures, a card opened beside it marked current, its
/// Running lane sortable by status.
pub fn register_local(registry: &mut Registry) {
    registry.local("src/board/Board/Board.stories.tsx", "Kestrel", kestrel);
}

thread_local! {
    static DATA: crate::data::Data = crate::data::Data::new();
}

/// Each item of a fixture list, as its props.
fn items(reference: &str) -> Vec<crate::data::Value> {
    let value = DATA
        .with(|data| data.fixture(reference))
        .expect("the board's fixtures are exported");
    value.array().map(<[_]>::to_vec).unwrap_or_default()
}

/// A fixture's item read as `T`.
fn de<T: serde::de::DeserializeOwned>(value: &crate::data::Value, scope: &crate::tree::Scope) -> T {
    Props::new(value, scope.clone()).de()
}

/// What the harness keeps: the card open beside the board, and the Running lane's order.
#[derive(Default)]
struct Opened {
    open: Option<SharedString>,
    order: Option<SharedString>,
}

fn kestrel(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    use althar_kit::foundations::vocabulary::TaskStatus;
    use althar_kit_board::{
        AcceptCard, AcceptCardProps, CallCard, CallCardProps, NextRow, NextRowProps, SettledRow,
        SettledRowProps, WorkCard, WorkCardProps, board_list,
    };
    use gpui_kit::{ElementId, Entity};

    let id = props.id();
    let empty = props.bool("empty");
    let up_next_empty = props.bool("upNextEmpty");
    let kept: Entity<Opened> =
        window.use_keyed_state((id.clone(), "opened"), cx, |_, _| Opened::default());
    let (open, order) = {
        let kept = kept.read(cx);
        (
            kept.open.clone(),
            kept.order.clone().unwrap_or("started".into()),
        )
    };
    let opener = |key: SharedString| {
        let kept = kept.clone();
        move |window: &mut Window, cx: &mut App| {
            kept.update(cx, |kept, _| kept.open = Some(key.clone()));
            window.refresh();
        }
    };
    let at = |key: &str| ElementId::from((id.clone(), SharedString::from(key.to_owned())));
    let scope = props.scope().clone();
    let list = |name: &str, skip: bool| {
        if skip {
            Vec::new()
        } else {
            items(&format!("work/board#/{name}"))
        }
    };
    let next = list("NEXT", empty || up_next_empty);
    let running = list("RUNNING", empty);
    let calls = list("CALLS", empty);
    let settled = list("SETTLED", empty);

    let rows: Vec<AnyElement> = next
        .iter()
        .enumerate()
        .map(|(i, value)| {
            let mut row: NextRowProps = de(value, &scope);
            row.place = i as u32 + 1;
            row.current = open.as_deref() == Some(&*row.task);
            let key = row.task.clone();
            NextRow::new(at(&format!("next-{key}")), row)
                .on_open(opener(key))
                .into_any_element()
        })
        .collect();
    let rank = |status: Option<TaskStatus>| match status.unwrap_or(TaskStatus::Running) {
        TaskStatus::Running => 0,
        TaskStatus::Paused => 1,
        TaskStatus::Queued => 2,
        TaskStatus::Stopped => 3,
        TaskStatus::Yours => 4,
        TaskStatus::Done => 5,
    };
    let mut works: Vec<WorkCardProps> = running.iter().map(|value| de(value, &scope)).collect();
    if order == "status" {
        works.sort_by_key(|work| rank(work.status));
    }
    let works: Vec<AnyElement> = works
        .into_iter()
        .map(|mut work| {
            work.current = open.as_deref() == Some(&*work.task);
            let key = work.task.clone();
            WorkCard::new(at(&format!("work-{key}")), work)
                .on_open(opener(key))
                .into_any_element()
        })
        .collect();
    let mut yours: Vec<AnyElement> = calls
        .iter()
        .map(|value| {
            let mut call: CallCardProps = de(value, &scope);
            call.current = open.as_deref() == Some(&*call.title);
            let key = call.title.clone();
            CallCard::new(at(&format!("call-{key}")), call)
                .on_open(opener(key))
                .into_any_element()
        })
        .collect();
    if !empty {
        let value = DATA
            .with(|data| data.fixture("work/board#/READY"))
            .expect("READY is exported");
        let mut ready: AcceptCardProps = de(&value, &scope);
        ready.current = open.as_deref() == Some(&*ready.task);
        let key = ready.task.clone();
        yours.push(
            AcceptCard::new(at("ready"), ready)
                .on_open(opener(key))
                .into_any_element(),
        );
    }
    let settled_rows: Vec<AnyElement> = settled
        .iter()
        .map(|value| {
            let mut row: SettledRowProps = de(value, &scope);
            let key = SharedString::from(format!("s{}", row.task));
            row.current = open.as_deref() == Some(&*key);
            SettledRow::new(at(&format!("settled-{}", row.task)), row)
                .on_open(opener(key))
                .into_any_element()
        })
        .collect();

    let counts = [
        (BoardLane::Next, rows.len() as u32),
        (BoardLane::Running, works.len() as u32),
        (
            BoardLane::Yours,
            if empty { 0 } else { calls.len() as u32 + 1 },
        ),
        (BoardLane::Settled, settled_rows.len() as u32),
    ];
    let lanes = counts
        .iter()
        .map(|(lane, count)| LaneCount {
            lane: *lane,
            count: *count,
            filled: None,
        })
        .collect();
    let sorting = {
        let kept = kept.clone();
        Rc::new(
            move |value: SharedString, window: &mut Window, cx: &mut App| {
                kept.update(cx, |kept, _| kept.order = Some(value));
                window.refresh();
            },
        )
    };
    let empty_next = board_empty(
        "Nothing queued".into(),
        Some("Tell the coordinator what you want done. The tasks it plans line up here.".into()),
        Some(
            althar_kit::primitives::LinkButton::new(at("talk"), "Talk to the coordinator")
                .into_any_element(),
        ),
    );
    let columns = vec![
        BoardColumn::new(at("next"), BoardLane::Next, counts[0].1)
            .empty_parts(empty_next)
            .children([board_list(&at("next-list"), rows).into_any_element()])
            .into_any_element(),
        BoardColumn::new(at("running"), BoardLane::Running, counts[1].1)
            .order(LaneChoice {
                label: "Order".into(),
                options: vec![
                    LaneOrder {
                        value: "started".into(),
                        label: "Oldest first".into(),
                    },
                    LaneOrder {
                        value: "status".into(),
                        label: "Status".into(),
                    },
                ],
                value: order,
                on_change: sorting,
            })
            .children(works)
            .into_any_element(),
        BoardColumn::new(at("yours"), BoardLane::Yours, counts[2].1)
            .children(yours)
            .into_any_element(),
        BoardColumn::new(at("settled"), BoardLane::Settled, counts[3].1)
            .children([board_list(&at("settled-list"), settled_rows).into_any_element()])
            .into_any_element(),
    ];
    let mut board = Board::new(id, "Kestrel’s work", lanes, columns);
    if let Some(folds) = props.get::<BoardFolds>("defaultFolds") {
        board = board.default_folds(folds);
    }
    if let Some(narrowest) = props.var("--lane-min").and_then(|min| props.css_px(&min)) {
        board = board.narrowest(narrowest);
    }
    if let Some(on) = props.handler("onPointerLane") {
        board = board.on_pointer_lane(move |lane, _, _| on.call(lane.map(BoardLane::as_str)));
    }
    board.into_any_element()
}

/// `StoppedUpNext.stories.tsx`' own `UpNext`: Up next with a row held for the person, and two tasks a lead stopped
/// once their work went into its own task, folded rows under it.
pub fn register_up_next(registry: &mut Registry) {
    registry.local(
        "src/board/Board/StoppedUpNext.stories.tsx",
        "UpNext",
        up_next,
    );
}

fn up_next(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    use althar_kit::foundations::vocabulary::Wait;
    use althar_kit_board::{FoldedRow, FoldedRowProps, NextRow, NextRowProps, board_list};
    use gpui_kit::ElementId;

    const PAIRING: &str = "Phone pairs with this Mac over Wi-Fi";
    let id = props.id();
    let at = |key: &'static str| ElementId::from((id.clone(), key));
    let held = NextRow::new(
        at("held"),
        NextRowProps {
            place: 1,
            task: "".into(),
            kind: None,
            continues: None,
            title: "Slim the coordinator’s brief".into(),
            wait: Wait::You,
            reason: "Held. Starts when you say".into(),
            current: false,
        },
    )
    .task_words(|_| String::new())
    .on_open(|_, _| {});
    let folded = |key: &'static str, title: &'static str| {
        FoldedRow::new(
            at(key),
            FoldedRowProps {
                title: title.into(),
                into: PAIRING.into(),
                at: Some("just now".into()),
                current: false,
                resuming: false,
            },
        )
        .on_open_into(|_, _| {})
        .on_open(|_, _| {})
        .on_resume(|_, _| {})
        .into_any_element()
    };
    let column = BoardColumn::new(at("next"), BoardLane::Next, 2).children([
        board_list(&at("held-list"), [held.into_any_element()]).into_any_element(),
        board_list(
            &at("folded-list"),
            [
                folded(
                    "pull",
                    "Mobile: crisp pull-to-reload icon, no scroll jump after",
                ),
                folded(
                    "picker",
                    "Mobile: model picker’s segment control doesn’t change model",
                ),
            ],
        )
        .into_any_element(),
    ]);
    let lanes = vec![LaneCount {
        lane: BoardLane::Next,
        count: 2,
        filled: None,
    }];
    Board::new(id, "Althar’s work", lanes, [column.into_any_element()]).into_any_element()
}
