//! `setup/Computers/Cloud`: Althar Cloud, where a workspace may run the tasks that would wait: a line on Computers
//! that says what it has cost this month ([`CloudLine`]), and its own page ([`CloudPage`]): the month's spend against
//! its limit, each day's as a bar, what runs there now, and when it runs.

use std::rc::Rc;

use althar_kit::{
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{BrandMark, Icon, IconName, brands::Brand},
    primitives::{LinkButton, Pressable, Select, SelectOption, percent},
};
use althar_words::{args::Month, types::CloudText, words};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use serde::Deserialize;

use crate::{SettingGroup, SettingList, SettingRow, SettingSwitch};

static STYLES: Module = Module::new("setup/Computers/Computers.module.css");
static CONTROL: Module = Module::new("setup/ControlCenter/ControlCenter.module.css");
static LOAD_PEEK: Module = Module::new("chrome/LoadMeter/LoadPeek.module.css");
static TILES: Module = Module::new("setup/ToolTiles/ToolTiles.module.css");

/// A task running on Althar Cloud now.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CloudRun {
    pub id: SharedString,
    pub title: SharedString,
    pub project: SharedString,
    #[serde(default)]
    pub mark: Option<Brand>,
    /// How long it has run, said.
    pub time: SharedString,
}

/// The month the spend is counted in.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CloudMonth {
    pub days: u32,
    pub today: u32,
    pub name: SharedString,
    pub first: SharedString,
    pub last: SharedString,
    pub next: SharedString,
}

/// What Althar Cloud has cost and run this month.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CloudUse {
    pub spent: f64,
    pub limit: Option<f64>,
    pub hours: f64,
    pub tasks: u32,
    pub daily: Vec<f64>,
    pub running: Vec<CloudRun>,
    pub auto: bool,
    pub rate: SharedString,
    pub month: CloudMonth,
}

/// A sum in dollars: whole where it is, to the cent where not.
pub fn dollars(n: f64) -> String {
    let figure = if n.fract() == 0. {
        format!("{n}")
    } else {
        format!("{n:.2}")
    };
    words().kit.setup.cloud.dollars(&figure)
}

/// Whether the month's limit is reached.
pub fn reached_of(usage: &CloudUse) -> bool {
    usage.limit.is_some_and(|limit| usage.spent >= limit)
}

fn spend_of(usage: &CloudUse, t: &CloudText) -> String {
    match usage.limit {
        None => dollars(usage.spent),
        Some(limit) => t.spent_of(&dollars(usage.spent), &dollars(limit)),
    }
}

/// Where the month's spend is heading: that its limit is reached, the day it will be at this pace, or what the
/// month comes to.
pub fn outlook_of(usage: &CloudUse, t: &CloudText) -> String {
    if reached_of(usage) {
        return t.reached.to_owned();
    }
    let per_day = usage.spent / f64::from(usage.month.today.max(1));
    let pace = per_day * f64::from(usage.month.days);
    match usage.limit {
        Some(limit) if pace > limit && per_day > 0. => {
            t.limit_by((limit / per_day).ceil(), &usage.month.name)
        }
        _ => t.pace(&dollars(pace.round())),
    }
}

/// The share of its limit spent, as the bar draws it.
fn bar(usage: &CloudUse) -> Option<El> {
    let limit = usage.limit?;
    Some(
        el(&LOAD_PEEK, "bar")
            .tag("span")
            .child(el(&LOAD_PEEK, "rest").tag("i").style(
                "width",
                format!("{}%", percent((usage.spent / limit).clamp(0., 1.) as f32)),
            )),
    )
}

/// An id under `id`.
fn sub(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::from((id.clone(), part.into()))
}

type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// Althar Cloud on Computers: one line, what it has cost this month, opening its page.
#[derive(IntoElement)]
pub struct CloudLine {
    id: ElementId,
    usage: CloudUse,
    on_click: Option<Then>,
}

impl CloudLine {
    pub fn new(id: impl Into<ElementId>, usage: CloudUse) -> CloudLine {
        CloudLine {
            id: id.into(),
            usage,
            on_click: None,
        }
    }

    pub fn on_click(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CloudLine {
        self.on_click = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for CloudLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.cloud;
        let usage = self.usage;
        let (spend, outlook, takes) = (
            spend_of(&usage, t),
            outlook_of(&usage, t),
            t.takes(usage.auto),
        );
        let name = format!("{} {takes} {} {spend} {outlook}", t.cloud, t.this_month);
        let on_click = self.on_click;
        let (root, pointer) = Pressable {
            on_click: on_click.map(|on| -> althar_kit::primitives::ClickHandler {
                Rc::new(move |_, window, cx| on(window, cx))
            }),
            ..Pressable::new(
                self.id.clone(),
                name.into(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        el(&CONTROL, "module opens")
            .class(&STYLES, "module lineModule")
            .tag("button")
            .id(self.id)
            .pointer(pointer)
            .on(root)
            .observed()
            .child(
                el(&STYLES, "head")
                    .tag("span")
                    .child(
                        el(&STYLES, "picture")
                            .tag("span")
                            .glyph(Icon::new(IconName::Cloud).size(16.)),
                    )
                    .child(
                        el(&STYLES, "names")
                            .tag("span")
                            .child(el(&STYLES, "name").tag("span").text(t.cloud))
                            .child(el(&STYLES, "kindLine").tag("span").text(takes)),
                    )
                    .child(
                        el(&STYLES, "lineSpend").tag("span").child(
                            el(&LOAD_PEEK, "row")
                                .child(el(&LOAD_PEEK, "name").tag("span").text(t.this_month))
                                .child(el(&LOAD_PEEK, "figure").tag("span").text(spend))
                                .children(bar(&usage))
                                .child(el(&LOAD_PEEK, "work").tag("span").text(outlook)),
                        ),
                    )
                    .child(
                        el(&STYLES, "chevron")
                            .tag("svg")
                            .styling(Icon::new(IconName::Chevron).size(11.)),
                    ),
            )
    }
}

/// A figure of the month, under its name.
fn stat(name: &'static str, figure: String) -> El {
    el(&STYLES, "stat")
        .tag("span")
        .child(el(&STYLES, "statName").tag("span").text(name))
        .child(el(&STYLES, "statFigure").tag("span").text(figure))
}

/// What runs on Althar Cloud now.
fn runs(usage: &CloudUse, t: &CloudText) -> El {
    if usage.running.is_empty() {
        return el(&STYLES, "line").tag("span").text(t.nothing_running);
    }
    el(&STYLES, "runs")
        .tag("span")
        .children(usage.running.iter().map(|run| {
            el(&STYLES, "run")
                .tag("span")
                .map(|part| match run.mark {
                    None => part.child(El::new().tag("span")),
                    Some(mark) => part.glyph(BrandMark::new(mark).size(12.)),
                })
                .child(el(&STYLES, "runTitle").tag("span").text(run.title.clone()))
                .child(
                    el(&STYLES, "runLine")
                        .tag("span")
                        .text(format!("{} · {}", run.project, run.time)),
                )
        }))
}

/// Each day's spend as a bar, the month along its foot.
fn daily(id: &ElementId, usage: &CloudUse, t: &CloudText) -> El {
    let most = usage.daily.iter().copied().fold(0.01, f64::max);
    let month = &usage.month;
    el(&STYLES, "daily")
        .tag("figure")
        .on(div()
            .id(sub(id, "daily"))
            .role(Role::Figure)
            .aria_label(t.daily_label(t.daily, &spend_of(usage, t))))
        .observed()
        .child(
            el(&STYLES, "days")
                .tag("span")
                .style(
                    "grid-template-columns",
                    format!("repeat({}, minmax(0, 1fr))", month.days),
                )
                .children((0..month.days as usize).map(|at| {
                    match usage.daily.get(at) {
                        None => el(&STYLES, "ahead").tag("i"),
                        Some(spent) => el(
                            &STYLES,
                            if at + 1 == month.today as usize {
                                "today"
                            } else {
                                "day"
                            },
                        )
                        .tag("i")
                        .style("height", format!("{}%", (spent / most * 100.).max(3.))),
                    }
                })),
        )
        .child(
            el(&STYLES, "dayAxis")
                .tag("figcaption")
                .child(El::new().tag("span").text(month.first.clone()))
                .child(
                    el(&STYLES, "todayMark")
                        .tag("span")
                        .style(
                            "left",
                            format!(
                                "{}%",
                                (f64::from(month.today) - 0.5) / f64::from(month.days) * 100.
                            ),
                        )
                        .text(t.today),
                )
                .child(El::new().tag("span").text(month.last.clone())),
        )
}

/// The month's limits offered.
const LIMITS: [&str; 4] = ["20", "40", "100", "none"];

type Turned = Rc<dyn Fn(bool, &mut Window, &mut App)>;
type Limited = Rc<dyn Fn(Option<f64>, &mut Window, &mut App)>;

/// Althar Cloud's own page.
#[derive(IntoElement)]
pub struct CloudPage {
    id: ElementId,
    usage: CloudUse,
    on_back: Option<Then>,
    on_auto: Option<Turned>,
    on_limit: Option<Limited>,
    on_leave: Option<Then>,
}

impl CloudPage {
    pub fn new(id: impl Into<ElementId>, usage: CloudUse) -> CloudPage {
        CloudPage {
            id: id.into(),
            usage,
            on_back: None,
            on_auto: None,
            on_limit: None,
            on_leave: None,
        }
    }

    /// Back to Computers; without it, the page stands alone.
    pub fn on_back(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CloudPage {
        self.on_back = Some(Rc::new(on));
        self
    }

    pub fn on_auto(mut self, on: impl Fn(bool, &mut Window, &mut App) + 'static) -> CloudPage {
        self.on_auto = Some(Rc::new(on));
        self
    }

    pub fn on_limit(
        mut self,
        on: impl Fn(Option<f64>, &mut Window, &mut App) + 'static,
    ) -> CloudPage {
        self.on_limit = Some(Rc::new(on));
        self
    }

    pub fn on_leave(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> CloudPage {
        self.on_leave = Some(Rc::new(on));
        self
    }
}

impl RenderOnce for CloudPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = &words().kit.setup.cloud;
        let id = self.id;
        let usage = self.usage;
        let limit: &'static str = match usage.limit {
            None => "none",
            Some(limit) => LIMITS
                .iter()
                .copied()
                .find(|one| *one == format!("{limit}"))
                .unwrap_or("40"),
        };
        let group =
            |key: &'static str, title: &'static str| SettingGroup::new(sub(&id, key), title);
        let back = self.on_back.map(|on_back| {
            let back_id = sub(&id, "back");
            let (root, pointer) = Pressable {
                on_click: Some(Rc::new(move |_, window, cx| on_back(window, cx))),
                ..Pressable::new(
                    back_id.clone(),
                    t.computers.into(),
                    forced::take(Kind::new("button")),
                )
            }
            .build(window, cx);
            el(&STYLES, "backTo")
                .tag("button")
                .id(back_id)
                .pointer(pointer)
                .on(root)
                .observed()
                .child(
                    el(&STYLES, "backChevron")
                        .tag("span")
                        .glyph(Icon::new(IconName::Chevron).size(11.)),
                )
                .text(t.computers)
        });
        let month = Month {
            name: &usage.month.name,
            next: &usage.month.next,
        };
        let spent = stat(t.spent, spend_of(&usage, t))
            .children(bar(&usage))
            .child(
                el(
                    &STYLES,
                    if reached_of(&usage) {
                        "statNote reached"
                    } else {
                        "statNote"
                    },
                )
                .tag("span")
                .text(outlook_of(&usage, t)),
            );
        let on_auto = self.on_auto;
        let on_limit = self.on_limit;
        let select_id = sub(&id, "limit-select");
        let mut leave = LinkButton::new(sub(&id, "leave"), t.leave);
        if let Some(on) = self.on_leave {
            leave = leave.on_click(move |_, window, cx| on(window, cx));
        }
        // The settings' own groups stand straight in the page: given the module's `group` class through
        // `.styling`, a group no longer stands among its siblings (its `:not(:first-child)` rule misses), so the
        // fainter rule between them (`.group.group:not(:first-child)`) isn't drawn.
        // The way back heads the page, so the first group under it keeps no rule above
        // (`.backTo + .group.group`), which the group, standing plainly, can't read of its sibling.
        let month_group =
            group("month", t.this_month).when(back.is_some(), |group| group.border_t(px(0.)));
        el(&STYLES, "computers")
            // A container: it keeps its size from frame to frame by its id.
            .id(sub(&id, "page"))
            .children(back)
            .element(
                month_group
                    .note(SharedString::from(format!(
                        "{} · {}",
                        t.resets(&month),
                        usage.rate
                    )))
                    .child(
                        el(&STYLES, "pageUse")
                            .tag("span")
                            .child(
                                el(&STYLES, "stats4")
                                    .tag("span")
                                    .child(spent)
                                    .child(stat(t.hours, t.hours_figure(usage.hours)))
                                    .child(stat(t.tasks, usage.tasks.to_string()))
                                    .child(stat(t.running_now, usage.running.len().to_string())),
                            )
                            .child(daily(&id, &usage, t)),
                    ),
            )
            .element(group("running", t.running_now).child(runs(&usage, t)))
            .element(
                group("when", t.when_it_runs).child(
                    SettingList::new()
                        .child(
                            SettingSwitch::build(
                                sub(&id, "auto"),
                                t.auto_title,
                                usage.auto,
                                false,
                                on_auto,
                            )
                            .note(SharedString::from(t.auto_note(usage.auto)))
                            .glyph(Icon::new(IconName::Play).size(14.)),
                        )
                        .child(
                            SettingRow::new(sub(&id, "limit"), t.limit_title, move |ids, _, _| {
                                let mut select = Select::new(
                                    select_id,
                                    LIMITS
                                        .iter()
                                        .map(|one| SelectOption {
                                            value: (*one).into(),
                                            label: match *one {
                                                "none" => t.no_limit.into(),
                                                sum => dollars(sum.parse().unwrap_or(0.)).into(),
                                            },
                                            disabled: false,
                                        })
                                        .collect(),
                                    Some(limit.into()),
                                )
                                .label(ids.labelled_by)
                                .width(110.);
                                if let Some(on_limit) = on_limit {
                                    select = select.on_change(move |one, window, cx| {
                                        on_limit(one.parse().ok(), window, cx)
                                    });
                                }
                                select.into_any_element()
                            })
                            .note(SharedString::from(t.limit_note))
                            .glyph(Icon::new(IconName::Stop).size(13.)),
                        ),
                ),
            )
            .child(el(&TILES, "foot").element(leave.class(&TILES, "danger")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn month() -> CloudMonth {
        CloudMonth {
            days: 30,
            today: 10,
            name: "November".into(),
            first: "1 Nov".into(),
            last: "30 Nov".into(),
            next: "1 Dec".into(),
        }
    }

    fn spent(spent: f64, limit: Option<f64>) -> CloudUse {
        CloudUse {
            spent,
            limit,
            hours: 0.,
            tasks: 0,
            daily: Vec::new(),
            running: Vec::new(),
            auto: true,
            rate: "".into(),
            month: month(),
        }
    }

    #[test]
    fn a_limit_is_reached_once_the_spend_meets_it() {
        assert!(reached_of(&spent(40., Some(40.))));
        assert!(!reached_of(&spent(39.99, Some(40.))));
        assert!(!reached_of(&spent(400., None)));
    }

    #[test]
    fn dollars_are_whole_where_they_are_and_to_the_cent_where_not() {
        assert!(dollars(12.).contains("12") && !dollars(12.).contains("12.00"));
        assert!(dollars(12.5).contains("12.50"));
    }

    use gpui_kit::{Role, Styled as _, TestAppContext, VisualTestContext, div, px};
    use std::{cell::RefCell, rc::Rc};

    use crate::harness::{Count, app, click, frame, named, of_role, open, painted, press};

    /// The web tests' `use`.
    fn usage() -> CloudUse {
        CloudUse {
            spent: 12.,
            limit: Some(40.),
            hours: 10.,
            tasks: 4,
            daily: vec![2., 4., 6.],
            running: Vec::new(),
            auto: true,
            rate: "$0.42 an hour a task".into(),
            month: CloudMonth {
                next: "1 December".into(),
                ..month()
            },
        }
    }

    /// What is painted, its spaces aside.
    fn solid(words: &str) -> String {
        words.split_whitespace().collect()
    }

    fn line(app: &mut TestAppContext, usage: CloudUse, pressed: Count) -> &mut VisualTestContext {
        open(app, move |_, _| {
            let pressed = pressed.clone();
            div()
                .w(px(600.))
                .child(CloudLine::new("cloud", usage.clone()).on_click(move |_, _| pressed.bump()))
                .into_any_element()
        })
    }

    fn words_of_line(usage: CloudUse) -> String {
        let mut app = app();
        let cx = line(&mut app, usage, Count::default());
        solid(&painted(cx))
    }

    #[test]
    fn says_how_it_takes_tasks_and_where_the_month_ends_at_this_pace() {
        assert_eq!(
            words_of_line(usage()),
            solid("Althar CloudRuns tasks that would waitThis month$12 of $40On pace for $36")
        );
        let manual = CloudUse {
            spent: 12.5,
            limit: None,
            auto: false,
            ..usage()
        };
        assert_eq!(
            words_of_line(manual),
            solid("Althar CloudRuns the tasks you send thereThis month$12.50On pace for $38")
        );
    }

    #[test]
    fn says_the_day_it_reaches_its_limit_at_this_pace_and_once_it_has_that_tasks_wait() {
        let at = |spent| words_of_line(CloudUse { spent, ..usage() });
        assert!(at(20.).contains(&solid("At this pace, the limit by 20 November")));
        assert!(at(40.).contains(&solid("At the limit: tasks wait for a worker")));
        assert!(at(0.).contains(&solid("On pace for $0")));
    }

    #[test]
    fn opens_althar_clouds_page() {
        let pressed = Count::default();
        let mut app = app();
        let cx = line(&mut app, usage(), pressed.clone());
        let button = of_role(cx, Role::Button)
            .into_iter()
            .find(|node| {
                node.node
                    .label()
                    .is_some_and(|name| name.contains("Althar Cloud"))
            })
            .expect("the line");
        click(button.bounds.center(), cx);
        assert_eq!(pressed.get(), 1);
    }

    /// What the web tests' `page` hears.
    #[derive(Clone, Default)]
    struct Calls {
        auto: Rc<RefCell<Vec<bool>>>,
        limit: Rc<RefCell<Vec<Option<f64>>>>,
        leave: Count,
    }

    fn page<'a>(
        app: &'a mut TestAppContext,
        usage: CloudUse,
        calls: &Calls,
    ) -> &'a mut VisualTestContext {
        app.update(gpui_kit::base::init);
        let calls = calls.clone();
        let cx = open(app, move |_, _| {
            let (auto, limit, leave) =
                (calls.auto.clone(), calls.limit.clone(), calls.leave.clone());
            div()
                .w(px(760.))
                .child(
                    CloudPage::new("page", usage.clone())
                        .on_auto(move |on, _, _| auto.borrow_mut().push(on))
                        .on_limit(move |to, _, _| limit.borrow_mut().push(to))
                        .on_leave(move |_, _| leave.bump()),
                )
                .into_any_element()
        });
        cx.simulate_resize(gpui_kit::size(px(900.), px(1600.)));
        frame(cx);
        cx
    }

    #[test]
    fn shows_what_runs_there_now_each_with_its_agent_where_it_has_one() {
        let run = |id: &str, title: &str, project: &str, time: &str| CloudRun {
            id: id.into(),
            title: title.into(),
            project: project.into(),
            time: time.into(),
            mark: None,
        };
        let running = CloudUse {
            running: vec![
                run("t1", "Find the flaky test", "Halyard", "14 min"),
                run("t2", "Write the docs", "Kestrel", "6 min"),
            ],
            ..usage()
        };
        let mut app = app();
        let cx = page(&mut app, running, &Calls::default());
        let said = solid(&painted(cx));
        assert!(said.contains(&solid("Find the flaky test")), "{said}");
        assert!(said.contains(&solid("Kestrel · 6 min")), "{said}");
        assert!(!said.contains(&solid("Nothing running")), "{said}");
    }

    #[test]
    fn takes_tasks_that_would_wait_as_its_switch_says_and_leaves() {
        let calls = Calls::default();
        let mut app = app();
        let cx = page(&mut app, usage(), &calls);
        assert!(solid(&painted(cx)).contains(&solid(
            "A task that would wait for a computer starts here instead."
        )));
        let switch = of_role(cx, Role::Switch)
            .into_iter()
            .find(|node| {
                node.node
                    .label()
                    .is_some_and(|name| name.contains("Run tasks here when they would wait"))
            })
            .expect("the switch");
        click(switch.bounds.center(), cx);
        assert_eq!(*calls.auto.borrow(), [false]);
        press("Stop using Althar Cloud", cx);
        assert_eq!(calls.leave.get(), 1);
    }

    fn limit_box(cx: &mut VisualTestContext) -> althar_kit::observe::Node {
        named(cx, Role::ComboBox, "Monthly limit").expect("Monthly limit")
    }

    #[test]
    fn shows_the_limit_it_has_and_no_limit_where_it_has_none() {
        for (limit, shown) in [(Some(100.), "$100"), (None, "No limit")] {
            let mut app = app();
            let cx = page(&mut app, CloudUse { limit, ..usage() }, &Calls::default());
            assert_eq!(limit_box(cx).node.value(), Some(shown));
        }
    }

    #[test]
    fn sets_the_limit_in_dollars_or_none() {
        let calls = Calls::default();
        let mut app = app();
        let cx = page(&mut app, usage(), &calls);
        for (option, sum) in [("$100", Some(100.)), ("No limit", None)] {
            click(limit_box(cx).bounds.center(), cx);
            frame(cx);
            let option = named(cx, Role::ListBoxOption, option).expect("the option");
            click(option.bounds.center(), cx);
            frame(cx);
            assert_eq!(calls.limit.borrow().last(), Some(&sum));
        }
    }
}
