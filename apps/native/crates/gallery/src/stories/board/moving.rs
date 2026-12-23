//! `Board.stories.tsx`' own `MovingBoard`: a board whose cards move as its work does, by the buttons over it.

use althar_kit::{
    foundations::vocabulary::{BoardLane, Outcome, TaskStatus, Wait},
    primitives::{Button, ButtonSize},
};
use althar_kit_board::{
    Board, BoardCard, BoardCardProps, BoardColumn, LaneCount, NextLine, NextLineProps, NextLineRow,
    NextRow, NextRowProps, SettledRow, SettledRowProps, board_list,
};
use gpui_kit::{
    AnyElement, App, ElementId, Entity, IntoElement as _, ParentElement as _, SharedString,
    Styled as _, Window, div, px,
};

use crate::tree::{Props, Registry};

pub fn register(registry: &mut Registry) {
    registry.local("src/board/Board/Board.stories.tsx", "MovingBoard", moving);
}

#[derive(Clone)]
struct Task {
    id: SharedString,
    title: SharedString,
    lane: BoardLane,
}

/// The story's state: its tasks, and how many it has made.
struct Work {
    tasks: Vec<Task>,
    made: usize,
}

/// The stories' `MOVING`.
fn tasks() -> Vec<Task> {
    [
        (
            "m1",
            "Shorten long commands in running pills",
            BoardLane::Next,
        ),
        (
            "m2",
            "Keep the composer’s draft across restarts",
            BoardLane::Next,
        ),
        (
            "m3",
            "Let a long dictation finish while you work",
            BoardLane::Next,
        ),
        (
            "m4",
            "Find why the dock flickers on resize",
            BoardLane::Running,
        ),
        ("m5", "Name the branch after the task", BoardLane::Running),
        ("m6", "Fix the failing CI", BoardLane::Yours),
        (
            "m7",
            "Plan usage: every agent, steer work, and prototypes",
            BoardLane::Settled,
        ),
    ]
    .into_iter()
    .map(|(id, title, lane)| Task {
        id: id.into(),
        title: title.into(),
        lane,
    })
    .collect()
}

/// The first task of `from`, into `lane`: at its foot, but Settled, where the latest is at the head.
fn send(tasks: &mut Vec<Task>, from: BoardLane, lane: BoardLane) {
    let Some(at) = tasks.iter().position(|task| task.lane == from) else {
        return;
    };
    let mut task = tasks.remove(at);
    task.lane = lane;
    match lane {
        BoardLane::Settled => tasks.insert(0, task),
        _ => tasks.push(task),
    }
}

/// Moves a row of the line to `to` among Up next's.
fn place(tasks: &mut Vec<Task>, moved: &str, to: usize) {
    let (mut line, rest): (Vec<Task>, Vec<Task>) = std::mem::take(tasks)
        .into_iter()
        .partition(|task| task.lane == BoardLane::Next);
    if let Some(at) = line.iter().position(|task| *task.id == *moved) {
        let task = line.remove(at);
        line.insert(to.min(line.len()), task);
    }
    *tasks = line.into_iter().chain(rest).collect();
}

/// A button over the board, which changes its work.
fn way(
    id: &ElementId,
    work: &Entity<Work>,
    label: &'static str,
    act: impl Fn(&mut Work) + 'static,
) -> AnyElement {
    let work = work.clone();
    Button::new((id.clone(), label), label)
        .size(ButtonSize::Small)
        .on_click(move |_, window, cx| {
            work.update(cx, |work, _| act(work));
            window.refresh();
        })
        .into_any_element()
}

fn moving(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let work = window.use_keyed_state((id.clone(), "work"), cx, |_, _| Work {
        tasks: tasks(),
        made: 0,
    });
    let now = work.read(cx).tasks.clone();
    let of = |lane: BoardLane| -> Vec<Task> {
        now.iter()
            .filter(|task| task.lane == lane)
            .cloned()
            .collect()
    };
    let at = |key: &str| ElementId::from((id.clone(), SharedString::from(key.to_owned())));

    let ways = [
        way(&id, &work, "Start the next", |work| {
            send(&mut work.tasks, BoardLane::Next, BoardLane::Running)
        }),
        way(&id, &work, "Finish one", |work| {
            send(&mut work.tasks, BoardLane::Running, BoardLane::Yours)
        }),
        way(&id, &work, "Merge one", |work| {
            send(&mut work.tasks, BoardLane::Yours, BoardLane::Settled)
        }),
        way(&id, &work, "Add one up next", |work| {
            work.tasks.push(Task {
                id: format!("new{}", work.made).into(),
                title: format!("A new task, {}", work.made + 1).into(),
                lane: BoardLane::Next,
            });
            work.made += 1;
        }),
        way(&id, &work, "Put the last up next first", |work| {
            if let Some(at) = work
                .tasks
                .iter()
                .rposition(|task| task.lane == BoardLane::Next)
            {
                let last = work.tasks.remove(at);
                work.tasks.insert(0, last);
            }
        }),
        way(&id, &work, "Clear one settled", |work| {
            if let Some(at) = work
                .tasks
                .iter()
                .position(|task| task.lane == BoardLane::Settled)
            {
                work.tasks.remove(at);
            }
        }),
    ];

    let next = of(BoardLane::Next);
    let rows = NextLineProps {
        rows: next
            .iter()
            .map(|task| NextLineRow {
                id: task.id.clone(),
                title: task.title.clone(),
                group: None,
            })
            .collect(),
        split: None,
    };
    let drawn = next.clone();
    let ids = at("row");
    let line = NextLine::new(at("line"), rows, move |row, place, _, _| {
        let Some(task) = drawn.iter().find(|task| *task.id == *row) else {
            return div().into_any_element();
        };
        NextRow::new(
            (ids.clone(), task.id.clone()),
            NextRowProps {
                place: place as u32,
                task: "".into(),
                kind: None,
                continues: None,
                title: task.title.clone(),
                wait: Wait::Workers,
                reason: "Starts when an agent is free".into(),
                current: false,
            },
        )
        .task_words(|_| String::new())
        .into_any_element()
    })
    .on_move({
        let work = work.clone();
        move |moved, to, cx| {
            work.update(cx, |work, _| place(&mut work.tasks, moved, to));
            None
        }
    });

    let cards = |lane: BoardLane, status: TaskStatus, word: &'static str| -> Vec<AnyElement> {
        of(lane)
            .into_iter()
            .map(|task| {
                BoardCard::new(
                    (at("card"), task.id.clone()),
                    BoardCardProps {
                        status: Some(status),
                        word: word.into(),
                        title: task.title.clone(),
                        ..BoardCardProps::default()
                    },
                )
                .moves(task.id)
                .into_any_element()
            })
            .collect()
    };
    let running = cards(BoardLane::Running, TaskStatus::Running, "Implement");
    let yours = cards(BoardLane::Yours, TaskStatus::Yours, "Ready to accept");
    let settled: Vec<AnyElement> = of(BoardLane::Settled)
        .into_iter()
        .map(|task| {
            SettledRow::new(
                (at("settled"), task.id.clone()),
                SettledRowProps {
                    outcome: Outcome::Merged,
                    task: "".into(),
                    title: task.title,
                    at: "now".into(),
                    kind: None,
                    meta: None,
                    current: false,
                    action: None,
                    error: None,
                },
            )
            .task_words(|_| String::new())
            .moves(task.id)
            .into_any_element()
        })
        .collect();

    let counts = [
        (BoardLane::Next, next.len() as u32),
        (BoardLane::Running, running.len() as u32),
        (BoardLane::Yours, yours.len() as u32),
        (BoardLane::Settled, settled.len() as u32),
    ];
    let lanes = counts
        .iter()
        .map(|(lane, count)| LaneCount {
            lane: *lane,
            count: *count,
            filled: None,
        })
        .collect();
    let column = |key: &str, at_lane: usize, children: Vec<AnyElement>| {
        BoardColumn::new(at(key), counts[at_lane].0, counts[at_lane].1)
            .children(children)
            .into_any_element()
    };
    let columns = vec![
        column("next", 0, vec![line.into_any_element()]),
        column("running", 1, running),
        column("yours", 2, yours),
        column(
            "settled-lane",
            3,
            vec![board_list(&at("settled-list"), settled).into_any_element()],
        ),
    ];
    div()
        .flex()
        .flex_col()
        .h_full()
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .p(px(12.))
                .children(ways),
        )
        .child(
            div().flex_1().min_h(px(0.)).child(
                Board::new(id.clone(), "Kestrel’s work", lanes, columns).version(
                    [
                        BoardLane::Next,
                        BoardLane::Running,
                        BoardLane::Yours,
                        BoardLane::Settled,
                    ]
                    .into_iter()
                    .map(|lane| (lane, of(lane).into_iter().map(|task| task.id).collect()))
                    .collect(),
                ),
            ),
        )
        .into_any_element()
}
