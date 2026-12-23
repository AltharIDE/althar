//! `setup/Runnables`: `<Runnables project runnables … />`, `<RunnableList … />`, `<AddRunnable way repositories scripts
//! … />` and `<EditRunnable name command own from repository repositories … />`, and `RunningPage.stories`' own
//! `Page`, a project's Settings › Running.

use althar_kit::{
    css::{Module, el},
    foundations::{Icon, IconName},
    primitives::{
        Button, ButtonSize, ButtonVariant, Code, HeadingLevel, IconButton, IconButtonSize,
    },
};
use althar_kit_setup::{
    SettingDrill, SettingGroup, SettingItem, SettingItems, SettingList, SettingRow, SettingsLayout,
    SettingsNav, SettingsNavProps,
    runnables::{
        AddRunnable, AddRunnableProps, EditRunnable, EditRunnableProps, ListedRunnable, RunFrom,
        RunnableList, RunnableListProps, Runnables,
    },
    setup_timeline::{FolderSetup, SetupBy, SetupTimeline},
};
use gpui_kit::{
    AnyElement, App, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
    div, px,
};
use serde_json::json;

use crate::tree::{Props, Registry};

const MODULE: &str = "src/setup/Runnables/Runnables.tsx";
const STORIES: &str = "src/setup/Runnables/RunningPage.stories.tsx";

/// Where a class of no module's is wanted for a wrapper that is only a style.
static STYLES: Module = Module::new("setup/Runnables/Runnables.module.css");

pub fn register(registry: &mut Registry) {
    registry.component(MODULE, "RunnableList", |props, _, _| {
        list(props).into_any_element()
    });
    registry.component(MODULE, "Runnables", runnables);
    registry.component(MODULE, "AddRunnable", add);
    registry.component(MODULE, "EditRunnable", edit);
    registry.local(STORIES, "Page", page);
}

/// The list with the story's handlers.
fn list(props: &Props) -> RunnableList {
    let mut list = RunnableList::new(props.id(), props.de::<RunnableListProps>());
    if let Some(on) = props.handler("onOrder") {
        list = list.on_order(move |ids, _, _| {
            on.call([ids.iter().map(|id| id.to_string()).collect::<Vec<_>>()])
        });
    }
    if let Some(on) = props.handler("onDefault") {
        list = list.on_default(move |id, _, _| on.call([id.to_string()]));
    }
    if let Some(on) = props.handler("onEdit") {
        list = list.on_edit(move |id, _, _| on.call([id.to_string()]));
    }
    if let Some(on) = props.handler("onRemove") {
        list = list.on_remove(move |id, _, _| on.call([id.to_string()]));
    }
    list
}

fn runnables(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut dialog = Runnables::new(
        props.id(),
        props.str("project").unwrap_or_default().to_string(),
        list(props),
    );
    if let Some(on) = props.handler("onAdd") {
        dialog = dialog.on_add(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onClose") {
        dialog = dialog.on_close(move |_, _| on.call(()));
    }
    dialog.into_any_element()
}

fn add(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut dialog = AddRunnable::new(props.id(), props.de::<AddRunnableProps>());
    if let Some(on) = props.handler("onAdd") {
        dialog = dialog.on_add(move |typed, _, _| {
            on.call([json!({
                "name": typed.name,
                "command": typed.command,
                "repository": typed.repository,
            })])
        });
    }
    if let Some(on) = props.handler("onAddScripts") {
        dialog = dialog.on_add_scripts(move |ids, _, _| {
            on.call([ids.iter().map(|id| id.to_string()).collect::<Vec<_>>()])
        });
    }
    if let Some(on) = props.handler("onAsk") {
        dialog = dialog.on_ask(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onClose") {
        dialog = dialog.on_close(move |_, _| on.call(()));
    }
    dialog.into_any_element()
}

fn edit(props: &Props, _: &mut Window, _: &mut App) -> AnyElement {
    let mut dialog = EditRunnable::new(props.id(), props.de::<EditRunnableProps>());
    if let Some(on) = props.handler("onSave") {
        dialog = dialog.on_save(move |changed, _, _| {
            on.call([json!({
                "name": changed.name,
                "command": changed.command,
                "repository": changed.repository,
            })])
        });
    }
    if let Some(on) = props.handler("onRemove") {
        dialog = dialog.on_remove(move |_, _| on.call(()));
    }
    if let Some(on) = props.handler("onClose") {
        dialog = dialog.on_close(move |_, _| on.call(()));
    }
    dialog.into_any_element()
}

/// `long.ts`: what a project of many labs and prototypes runs, as Althar's own does.
fn long() -> Vec<ListedRunnable> {
    const LABS: [&str; 18] = [
        "thread",
        "preset-offer",
        "scratch",
        "new-project",
        "drafting",
        "search",
        "errand",
        "graph",
        "conversation-bar",
        "ship",
        "blockers",
        "workspaces",
        "import",
        "issue-part",
        "whole-team",
        "connect-workspace",
        "design",
        "clone-panel",
    ];
    const PROTOTYPES: [&str; 9] = [
        "task-setup",
        "handoff",
        "clear-chat",
        "capable",
        "browser",
        "many-repos",
        "settings",
        "small-change",
        "branch-card",
    ];
    let words = |slug: &str| {
        let mut chars = slug.chars();
        let first: String = chars
            .next()
            .into_iter()
            .flat_map(char::to_uppercase)
            .collect();
        format!("{first}{}", chars.as_str().replace('-', " "))
    };
    let one =
        |id: &str, name: Option<&str>, command: &str, about: &str, from: RunFrom| ListedRunnable {
            id: id.to_string().into(),
            name: name.map(|name| name.to_string().into()),
            command: command.to_string().into(),
            about: about.to_string().into(),
            from: Some(from),
        };
    let mut all = vec![
        one(
            "desktop",
            Some("Desktop app"),
            "bun run dev",
            "althar · Worked out from the repository",
            RunFrom::Repository,
        ),
        one(
            "storybook",
            Some("Storybook"),
            "bun --filter @althar/ui storybook",
            "althar · Added by you",
            RunFrom::Person,
        ),
        one(
            "site",
            Some("Public site"),
            "bun run site",
            "althar · Added by you",
            RunFrom::Person,
        ),
        one(
            "fresh",
            Some("Desktop app, fresh profile"),
            "ALTHAR_PROFILE=\"$(mktemp -d -t althar-fresh)\" bun run dev",
            "althar · Added by you",
            RunFrom::Person,
        ),
        one(
            "mobile",
            Some("Mobile app"),
            "bunx expo start --dev-client",
            "althar-mobile · Added by the coordinator",
            RunFrom::Coordinator,
        ),
    ];
    for slug in LABS {
        all.push(one(
            &format!("lab-{slug}"),
            Some(&format!("{} lab", words(slug))),
            &format!("../../node_modules/.bin/vp dev --config lab/{slug}/vite.config.ts"),
            "althar · Kept by an agent",
            RunFrom::Agent,
        ));
    }
    for slug in PROTOTYPES {
        all.push(one(
            &format!("prototype-{slug}"),
            Some(&format!("{} prototype", words(slug))),
            &format!("./node_modules/.bin/vp dev --config prototypes/{slug}/vite.config.mjs"),
            "althar · Kept by an agent",
            RunFrom::Agent,
        ));
    }
    all.push(one(
        "responsiveness",
        None,
        "bunx vp test run --config vite.real.config.ts tests/real/responsiveness.test.ts",
        "althar · Kept by an agent",
        RunFrom::Agent,
    ));
    all.push(one(
        "bench",
        None,
        "bunx vp test bench --run",
        "althar · Kept by an agent",
        RunFrom::Agent,
    ));
    all.push(one(
        "wrangler",
        Some("Report worker"),
        "bunx wrangler dev",
        "althar · Kept by an agent",
        RunFrom::Agent,
    ));
    all
}

/// How many of what Run starts are in sight until all are asked for.
const SHOWN: usize = 6;

/// A repository's setup, as the page keeps it.
#[derive(Clone)]
struct Repository {
    id: &'static str,
    name: &'static str,
    setup: Option<FolderSetup>,
}

/// What the page keeps while it is open.
#[derive(Clone)]
struct Kept {
    order: Vec<ListedRunnable>,
    all: bool,
    setups: Vec<Repository>,
    opened: Option<&'static str>,
}

fn lines(lines: &[&str]) -> Vec<SharedString> {
    lines.iter().map(|line| line.to_string().into()).collect()
}

/// `Page`: a project's Settings › Running, laid out as the desktop app's RunningSection lays it: what Run starts,
/// dozens of labs and prototypes among them, the first few in sight; each repository's setup, a module that opens in
/// place of the page into a task's folder through its life; then where its tasks' work goes, with the way to change
/// it.
fn page(props: &Props, window: &mut Window, cx: &mut App) -> AnyElement {
    let id = props.id();
    let kept = window.use_keyed_state((id.clone(), "page"), cx, |_, _| Kept {
        order: long(),
        all: false,
        setups: vec![
            Repository {
                id: "althar",
                name: "althar",
                setup: Some(FolderSetup {
                    copy: lines(&[".env", "apps/desktop/.env.local"]),
                    commands: lines(&[
                        "bun install --frozen-lockfile",
                        "bunx playwright install chromium",
                    ]),
                    teardown: Some(lines(&["docker compose down --volumes"])),
                    by: Some(SetupBy::Agent),
                }),
            },
            Repository {
                id: "mobile",
                name: "althar-mobile",
                setup: None,
            },
        ],
        opened: None,
    });
    let now = kept.read(cx).clone();
    let sub = |part: &str| ElementId::from((id.clone(), SharedString::from(part.to_string())));

    let nav: SettingsNavProps = serde_json::from_value(json!({
        "label": "Project settings",
        "groups": [
            [
                { "id": "general", "title": "General", "icon": "gear" },
                { "id": "code", "title": "Code and issues", "icon": "plug" },
            ],
            [
                { "id": "tasks", "title": "Tasks", "icon": "work" },
                { "id": "rules", "title": "Rules", "icon": "lock" },
                { "id": "running", "title": "Running", "icon": "play" },
            ],
            [{ "id": "notes", "title": "Notes", "icon": "quote" }],
        ],
        "value": "running",
        "action": { "title": "Remove from Althar…", "icon": "close", "danger": true },
    }))
    .expect("the project's sections read as SettingsNav's props");
    let side = SettingsNav::new(sub("nav"), nav);

    let body: AnyElement = match now
        .opened
        .and_then(|opened| now.setups.iter().find(|one| one.id == opened))
    {
        Some(drilled) => {
            let (changed, cleared) = (kept.clone(), kept.clone());
            let (id_a, id_b) = (drilled.id, drilled.id);
            let closed = kept.clone();
            SettingDrill::new(
                sub("drill"),
                drilled.name,
                "Running",
                SetupTimeline::new(sub("timeline"), drilled.setup.clone())
                    .on_change(move |next, window, cx| {
                        let setup = FolderSetup {
                            copy: next.copy.clone(),
                            commands: next.commands.clone(),
                            teardown: Some(next.teardown.clone()),
                            by: Some(SetupBy::Person),
                        };
                        changed.update(cx, |kept, _| {
                            if let Some(one) = kept.setups.iter_mut().find(|one| one.id == id_a) {
                                one.setup = Some(setup);
                            }
                        });
                        window.refresh();
                    })
                    .on_clear(move |window, cx| {
                        cleared.update(cx, |kept, _| {
                            if let Some(one) = kept.setups.iter_mut().find(|one| one.id == id_b) {
                                one.setup = None;
                            }
                        });
                        window.refresh();
                    }),
            )
            .aside("Setup and teardown")
            .heading_level(HeadingLevel::H3)
            .on_back(move |window, cx| {
                closed.update(cx, |kept, _| kept.opened = None);
                window.refresh();
            })
            .into_any_element()
        }
        None => {
            let on_add = props.handler("onAdd");
            let on_edit = props.handler("onEdit");
            let on_works_in = props.handler("onWorksIn");
            let shown: Vec<&ListedRunnable> = if now.all {
                now.order.iter().collect()
            } else {
                now.order.iter().take(SHOWN).collect()
            };
            let items = shown.iter().enumerate().map(|(at, one)| {
                let label: SharedString = one.name.clone().unwrap_or_else(|| one.command.clone());
                let row =
                    ElementId::from((id.clone(), SharedString::from(format!("item-{}", one.id))));
                // The web's fragment: each a child of `.itemActions`, which sets their 2px gap; `SettingItem` takes one element.
                let mut actions = div().flex().items_center().gap(px(2.));
                if at > 0 {
                    let (kept, rid) = (kept.clone(), one.id.clone());
                    actions = actions.child(
                        IconButton::new(
                            ElementId::from((row.clone(), "first")),
                            IconName::Play,
                            format!("Make {label} what Run starts"),
                        )
                        .size(IconButtonSize::Small)
                        .on_click(move |_, window, cx| {
                            kept.update(cx, |kept, _| {
                                if let Some(at) = kept.order.iter().position(|one| one.id == rid) {
                                    let one = kept.order.remove(at);
                                    kept.order.insert(0, one);
                                }
                            });
                            window.refresh();
                        }),
                    );
                }
                let (on, rid) = (on_edit.clone(), one.id.to_string());
                actions = actions.child(
                    IconButton::new(
                        ElementId::from((row.clone(), "edit")),
                        IconName::Pencil,
                        format!("Change {label}"),
                    )
                    .size(IconButtonSize::Small)
                    .on_click(move |_, _, _| {
                        if let Some(on) = &on {
                            on.call([rid.clone()]);
                        }
                    }),
                );
                let (kept, rid) = (kept.clone(), one.id.clone());
                actions = actions.child(
                    IconButton::new(
                        ElementId::from((row.clone(), "remove")),
                        IconName::Close,
                        format!("Take out {label}"),
                    )
                    .size(IconButtonSize::Small)
                    .on_click(move |_, window, cx| {
                        kept.update(cx, |kept, _| kept.order.retain(|one| one.id != rid));
                        window.refresh();
                    }),
                );
                let item = match &one.name {
                    Some(name) => SettingItem::new(row.clone(), name.clone())
                        .detail(one.command.clone())
                        .mono(true),
                    None => SettingItem::new(
                        row.clone(),
                        el(&STYLES, "")
                            .tag("code")
                            .text(one.command.clone())
                            .into_any_element(),
                    ),
                };
                item.icon(if at == 0 {
                    IconName::Play
                } else {
                    IconName::Terminal
                })
                .aside(one.about.split(" · ").next().unwrap_or("").to_string())
                .actions(actions)
            });
            let more = {
                let kept = kept.clone();
                el(&STYLES, "").style("justify-self", "start").styling(
                    Button::new(
                        sub("all"),
                        if now.all {
                            "Fewer".to_string()
                        } else {
                            format!("All {}", now.order.len())
                        },
                    )
                    .variant(ButtonVariant::Quiet)
                    .size(ButtonSize::Small)
                    .expanded(now.all)
                    .on_click(move |_, window, cx| {
                        kept.update(cx, |kept, _| kept.all = !kept.all);
                        window.refresh();
                    }),
                )
            };
            let mut run = SettingGroup::new(sub("run"), "What Run starts")
                .heading_level(HeadingLevel::H3)
                .note("Run starts the first; the rest are in its list. An agent runs the first unless it’s told otherwise.")
                .action(
                    Button::new(sub("add"), "Add")
                        .variant(ButtonVariant::Quiet)
                        .size(ButtonSize::Small)
                        .icon(IconName::Plus)
                        .on_click(move |_, _, _| {
                            if let Some(on) = &on_add {
                                on.call(());
                            }
                        }),
                );
            run = run
                .child(
                    SettingItems::new(sub("run-items"))
                        .label("What Run starts")
                        .items(items),
                )
                .child(more);
            let setups = now.setups.iter().map(|one| {
                let row =
                    ElementId::from((id.clone(), SharedString::from(format!("setup-{}", one.id))));
                let (opened, rid) = (kept.clone(), one.id);
                let mut item = SettingItem::new(row, one.name)
                    .icon(IconName::Folder)
                    .detail(match &one.setup {
                        None => "Nothing to set up".to_string(),
                        Some(setup) => format!(
                            "{} commands · {} files copied",
                            setup.commands.len(),
                            setup.copy.len()
                        ),
                    })
                    .on_open(move |window, cx| {
                        opened.update(cx, |kept, _| kept.opened = Some(rid));
                        window.refresh();
                    });
                if one.setup.as_ref().and_then(|setup| setup.by) == Some(SetupBy::Agent) {
                    item = item.aside("By an agent");
                }
                item
            });
            let setup = SettingGroup::new(sub("setup"), "Setup and teardown")
                .heading_level(HeadingLevel::H3)
                .child(
                    SettingItems::new(sub("setup-items"))
                        .label("Setup and teardown")
                        .items(setups),
                );
            let goes = SettingGroup::new(sub("goes"), "Where its work goes")
                .heading_level(HeadingLevel::H3)
                .child(
                    SettingList::new().child(
                        SettingRow::new(sub("worktrees"), "Worktrees", {
                            let change = sub("change");
                            move |ids, _, _| {
                                let on = on_works_in.clone();
                                Button::new(change.clone(), "Change")
                                    .size(ButtonSize::Small)
                                    .description(ids.labelled_by)
                                    .on_click(move |_, _, _| {
                                        if let Some(on) = &on {
                                            on.call(());
                                        }
                                    })
                                    .into_any_element()
                            }
                        })
                        // The web's `<Code>` is inline, as wide as its words.
                        .note(
                            div()
                                .flex()
                                .child(Code::new().child("~/Althar/althar"))
                                .into_any_element(),
                        )
                        // `style={{ color: 'var(--t-3)' }}`.
                        .mark(
                            Icon::new(IconName::Folder)
                                .size(15.)
                                .text_color(althar_kit::theme::colour(props.theme().t_3)),
                        ),
                    ),
                );
            // The page's `.body` sets the groups' 30px gap on its children; `SettingsLayout` takes one body.
            div()
                .flex()
                .flex_col()
                .gap(px(30.))
                .child(run)
                .child(setup)
                .child(goes)
                .into_any_element()
        }
    };
    div()
        .min_h(window.viewport_size().height)
        .child(
            SettingsLayout::new(id, "running", "Running", side, body)
                .heading_level(HeadingLevel::H2),
        )
        .into_any_element()
}
