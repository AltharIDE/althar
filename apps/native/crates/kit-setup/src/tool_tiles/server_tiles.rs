//! `setup/ServerTiles`: Settings › MCP servers, as tiles (ADR-097): a tile per server of the person's, three across like
//! the quick cards. Its round switch gives it to every role or none; its name opens it in place, with a way back.
//! Under the name, what waits first: it failed to start (red), then what waits on the person (violet): it runs two
//! ways, or an agent isn't signed in; else who gets it and where. Failed tiles sort first, then those that wait.
//! Add a server is the dashed tile at the end. A repository's own (`.mcp.json`) sit in a group of their own. Then
//! the person's agents outside Althar: Same servers everywhere, which says before it turns on what each agent gets
//! and what it leaves alone, and asks on the way off whether what it copied stays; and What it changed, while it
//! changed something, which opens to each change with its Undo.

use std::rc::Rc;

use althar_kit::{
    control::focus_handle,
    css::{El, Module, el},
    forced::{self, Kind},
    foundations::{BrandMark, Icon, IconName},
    motion::list_motion::{Lists, Options as MotionOptions, list_motion},
    observe::Observe as _,
    primitives::{
        Button, ButtonVariant, Dialog, HeadingLevel, LinkButton, Pressable, Problem, Provide,
        VisuallyHidden,
    },
};
use althar_words::words;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Window,
    div,
};

use super::{
    STYLES,
    server_sheet::SheetGone,
    starters::server_starters,
    tool_parts::{
        AddTile, StarterTile, TileGrid, TileLine, TileTone, TilesFailed, TilesKind, TilesLoading,
        ToolGroup, ToolPlace, ToolTile, ToolsEmpty, project_name, reach_of,
    },
    tools::{
        ServerStarter, ServerTileModel, StarterWay, SyncKind, TOOL_ROLES, ToolAgentView,
        ToolHereState, ToolProjectView, ToolRoleId, ToolSignInState, ToolSyncChange, ToolSyncModel,
    },
};
use crate::{
    control_center::ControlDetail,
    control_center::ControlLine,
    control_center::ControlToggle,
    control_center::{focus_where_lost, opening},
    said::{Bit, Said},
};

/// `ControlCenter.module.css`, whose module the What it changed tile is drawn as.
static CONTROL: Module = Module::new("setup/ControlCenter/ControlCenter.module.css");

/// The file a repository keeps its own servers in.
const MCP_FILE: &str = ".mcp.json";

/// What What it changed is found by, as its `data-tile`.
const CHANGES: &str = "what-it-changed";

type Do = Rc<dyn Fn(&mut Window, &mut App)>;
type Open = Rc<dyn Fn(Option<SharedString>, &mut Window, &mut App)>;
type Sheet = Rc<dyn Fn(&ServerTileModel, Do) -> AnyElement>;
type OnRoles = Rc<dyn Fn(&ServerTileModel, Vec<ToolRoleId>, &mut Window, &mut App)>;
type OnAdd = Rc<dyn Fn(Option<&ServerStarter>, &mut Window, &mut App)>;
type OnSync = Rc<dyn Fn(bool, bool, &mut Window, &mut App)>;
type OnUndo = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type OnOpenChange = Rc<dyn Fn(Option<&SharedString>, &mut Window, &mut App)>;

/// Escape steps back out of an opened one, unless something inside it heard it first.
pub(super) fn escape_back(on_back: Do) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        if event.keystroke.key != "escape" || window.default_prevented() {
            return;
        }
        window.prevent_default();
        on_back(window, cx);
    }
}

/// What waits first on a server, if anything: it failed; it runs two ways while sync is on; an agent that runs it
/// isn't signed in.
pub fn server_waits(
    server: &ServerTileModel,
    agents: &[ToolAgentView],
    sync: bool,
) -> Option<(TileTone, String)> {
    let t = &words().kit.setup.server_tiles;
    if server.failed.is_some() {
        return Some((TileTone::Failed, t.failed.to_owned()));
    }
    let differs = agents
        .iter()
        .find(|agent| server.here.get(&agent.id) == Some(&ToolHereState::Differs));
    if sync && let Some(agent) = differs {
        return Some((TileTone::Yours, t.two_ways(&agent.name)));
    }
    let runs: Vec<&ToolAgentView> = agents
        .iter()
        .filter(|agent| {
            server
                .sign_in
                .get(&agent.id)
                .is_some_and(|state| *state != ToolSignInState::None)
        })
        .collect();
    let left: Vec<&ToolAgentView> = runs
        .iter()
        .copied()
        .filter(|agent| server.sign_in.get(&agent.id) == Some(&ToolSignInState::No))
        .collect();
    if !left.is_empty() {
        let names: Vec<&str> = left.iter().map(|agent| agent.name.as_ref()).collect();
        return Some((
            TileTone::Yours,
            t.not_signed_in(&names, left.len() == runs.len() && left.len() > 1),
        ));
    }
    None
}

fn rank(waits: &Option<(TileTone, String)>) -> u8 {
    match waits {
        None => 2,
        Some((TileTone::Failed, _)) => 0,
        Some((TileTone::Yours, _)) => 1,
    }
}

/// Where a server often added runs, short: its host, or its command without the runner.
fn starts_at(one: &ServerStarter) -> String {
    match one.way {
        StarterWay::Command => {
            let runs = one.runs.as_ref();
            let runs = runs.strip_prefix("npx ").unwrap_or(runs);
            runs.strip_prefix("-y ").unwrap_or(runs).to_owned()
        }
        StarterWay::Address => match one.runs.split_once("://") {
            Some((_, rest)) => rest
                .split(['/', '?', '#'])
                .next()
                .unwrap_or(rest)
                .to_owned(),
            None => one.runs.to_string(),
        },
    }
}

fn name_of(agents: &[ToolAgentView], id: &str) -> SharedString {
    agents
        .iter()
        .find(|one| one.id.as_ref() == id)
        .map(|one| one.name.clone())
        .unwrap_or_else(|| id.to_owned().into())
}

/// A change in words: You added notion to Claude Code. Copied to Codex and OpenCode.
fn said(change: &ToolSyncChange, agents: &[ToolAgentView]) -> String {
    let (t, tw) = (
        &words().kit.setup.server_tiles,
        &words().kit.setup.tool_words,
    );
    match change.kind {
        SyncKind::Copied => {
            let to: Vec<SharedString> = change.to.iter().map(|id| name_of(agents, id)).collect();
            let to: Vec<&str> = to.iter().map(|name| name.as_ref()).collect();
            t.copied(&change.name, &name_of(agents, &change.from), &tw.and(&to))
        }
        SyncKind::TookOut => t.took_out(&change.name, &name_of(agents, &change.from)),
    }
}

/// What the person asked of Same servers everywhere.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asking {
    Nothing,
    On,
    Off,
}

/// Settings › MCP servers: the person's servers as tiles, a repository's own, and their agents outside Althar.
#[derive(IntoElement)]
pub struct ServerTiles {
    id: ElementId,
    servers: Vec<ServerTileModel>,
    agents: Vec<ToolAgentView>,
    projects: Vec<ToolProjectView>,
    sync: ToolSyncModel,
    loading: bool,
    error: Option<SharedString>,
    on_retry: Option<Do>,
    open: Option<Option<SharedString>>,
    default_open: Option<SharedString>,
    on_open_change: Option<OnOpenChange>,
    sheet: Option<Sheet>,
    on_roles: Option<OnRoles>,
    on_add: Option<OnAdd>,
    on_sync: Option<OnSync>,
    on_undo: Option<OnUndo>,
    heading_level: HeadingLevel,
}

impl ServerTiles {
    pub fn new(
        id: impl Into<ElementId>,
        servers: Vec<ServerTileModel>,
        agents: Vec<ToolAgentView>,
        projects: Vec<ToolProjectView>,
        sync: ToolSyncModel,
    ) -> ServerTiles {
        ServerTiles {
            id: id.into(),
            servers,
            agents,
            projects,
            sync,
            loading: false,
            error: None,
            on_retry: None,
            open: None,
            default_open: None,
            on_open_change: None,
            sheet: None,
            on_roles: None,
            on_add: None,
            on_sync: None,
            on_undo: None,
            heading_level: HeadingLevel::H3,
        }
    }

    /// The servers are still being read: their place, in their shape.
    pub fn loading(mut self, loading: bool) -> ServerTiles {
        self.loading = loading;
        self
    }

    /// Why they couldn't be read, in words; with `on_retry`, Try again beside it.
    pub fn error(mut self, error: Option<SharedString>) -> ServerTiles {
        self.error = error;
        self
    }

    pub fn on_retry(mut self, on: impl Fn(&mut Window, &mut App) + 'static) -> ServerTiles {
        self.on_retry = Some(Rc::new(on));
        self
    }

    /// The open server's id, controlled; `None` for the tiles.
    pub fn open(mut self, open: Option<SharedString>) -> ServerTiles {
        self.open = Some(open);
        self
    }

    pub fn default_open(mut self, open: Option<SharedString>) -> ServerTiles {
        self.default_open = open;
        self
    }

    pub fn on_open_change(
        mut self,
        on: impl Fn(Option<&SharedString>, &mut Window, &mut App) + 'static,
    ) -> ServerTiles {
        self.on_open_change = Some(Rc::new(on));
        self
    }

    /// An opened server, in place of the tiles: a `ServerSheet`, given its way back. Without it, a name opens nothing.
    pub fn sheet(
        mut self,
        sheet: impl Fn(&ServerTileModel, Do) -> AnyElement + 'static,
    ) -> ServerTiles {
        self.sheet = Some(Rc::new(sheet));
        self
    }

    /// A tile's round switch: every role, or none.
    pub fn on_roles(
        mut self,
        on: impl Fn(&ServerTileModel, Vec<ToolRoleId>, &mut Window, &mut App) + 'static,
    ) -> ServerTiles {
        self.on_roles = Some(Rc::new(on));
        self
    }

    /// Add a server, or one often added, filled in. Without it, nothing offers to add.
    pub fn on_add(
        mut self,
        on: impl Fn(Option<&ServerStarter>, &mut Window, &mut App) + 'static,
    ) -> ServerTiles {
        self.on_add = Some(Rc::new(on));
        self
    }

    /// Same servers everywhere, on; or off, with what it copied left in or taken back out.
    pub fn on_sync(
        mut self,
        on: impl Fn(bool, bool, &mut Window, &mut App) + 'static,
    ) -> ServerTiles {
        self.on_sync = Some(Rc::new(on));
        self
    }

    /// Undo a change it made, or put back one taken out.
    pub fn on_undo(mut self, on: impl Fn(&str, &mut Window, &mut App) + 'static) -> ServerTiles {
        self.on_undo = Some(Rc::new(on));
        self
    }

    /// The rank of the groups' names: one under the section's title.
    pub fn heading_level(mut self, level: HeadingLevel) -> ServerTiles {
        self.heading_level = level;
        self
    }
}

impl RenderOnce for ServerTiles {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // The tile opened in place has the focus again as the tiles come back.
        let opened = opening(&self.id, window, cx);
        Provide::new(opened, self.drawn(window, cx))
    }
}

impl ServerTiles {
    fn drawn(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let (t, tw) = (
            &words().kit.setup.server_tiles,
            &words().kit.setup.tool_words,
        );
        let id = self.id.clone();
        let level = self.heading_level;
        let kept_open = window.use_keyed_state((id.clone(), "open"), cx, {
            let start = self.default_open.clone();
            move |_, _| start
        });
        let changes_open = window.use_keyed_state((id.clone(), "changes"), cx, |_, _| false);
        let open_id = match &self.open {
            Some(open) => open.clone(),
            None => kept_open.read(cx).clone(),
        };
        let showing_changes = *changes_open.read(cx);
        let set_open: Open = {
            let controlled = self.open.is_some();
            let on_open_change = self.on_open_change.clone();
            Rc::new(move |next, window, cx| {
                if !controlled {
                    let next = next.clone();
                    kept_open.update(cx, |open, cx| {
                        *open = next;
                        cx.notify();
                    });
                }
                if let Some(on) = &on_open_change {
                    on(next.as_ref(), window, cx);
                }
            })
        };
        let set_changes = {
            let changes_open = changes_open.clone();
            move |on: bool, cx: &mut App| {
                changes_open.update(cx, |open, cx| {
                    *open = on;
                    cx.notify();
                });
            }
        };
        let root = el(&STYLES, "section").id((id.clone(), "section"));
        let opened = self
            .sheet
            .as_ref()
            .and(open_id.as_ref())
            .and_then(|open| self.servers.iter().find(|one| &one.id == open));
        // The server last opened, whose sheet may have been asking something as it went.
        let last = window.use_keyed_state((id.clone(), "last-opened"), cx, |_, _| None);
        let back: Do = {
            let set_open = set_open.clone();
            Rc::new(move |window, cx| set_open(None, window, cx))
        };
        if let (Some(server), Some(sheet)) = (opened, &self.sheet) {
            last.update(cx, |last, _| *last = Some(server.clone()));
            return root.element(sheet(server, back)).into_any_element();
        }
        let root = match (last.read(cx).clone(), &self.sheet) {
            (Some(server), Some(sheet)) => {
                root.element(Provide::new(Rc::new(SheetGone), sheet(&server, back)))
            }
            _ => root,
        };
        if showing_changes {
            let back: Do = Rc::new(move |_, cx| set_changes(false, cx));
            return root
                .element(changes_view(
                    &id,
                    self.sync.changes.as_deref().unwrap_or(&[]),
                    &self.agents,
                    back,
                    self.on_undo.clone(),
                    level,
                ))
                .into_any_element();
        }
        if self.loading {
            return root
                .element(TilesLoading::new((id, "loading"), tw.loading))
                .into_any_element();
        }
        if let Some(error) = self.error.clone() {
            let mut failed = TilesFailed::new((id, "failed"), error, tw.retry);
            if let Some(on_retry) = self.on_retry.clone() {
                failed = failed.on_retry(move |window, cx| on_retry(window, cx));
            }
            return root.element(failed).into_any_element();
        }

        let on_add = self.on_add.clone();
        // A tile as it stands: what fades once its server is gone, too.
        let still = {
            let (id, agents, projects, syncs) = (
                id.clone(),
                self.agents.clone(),
                self.projects.clone(),
                self.sync.on,
            );
            Rc::new(move |server: &ServerTileModel| -> ToolTile {
                let waits = server_waits(server, &agents, syncs);
                let mut tile = ToolTile::new(
                    (
                        id.clone(),
                        SharedString::from(format!("tile-{}", server.id)),
                    ),
                    server.id.clone(),
                    server.name.clone(),
                    !server.roles.is_empty(),
                )
                .brand(server.brand);
                match waits {
                    Some((tone, words)) => {
                        let needs = match tone {
                            TileTone::Yours => {
                                format!(" , {}", althar_words::words().kit.setup.control_line.yours)
                            }
                            TileTone::Failed => String::new(),
                        };
                        tile = tile
                            .opens_name(format!("{} {words}{needs}", server.name))
                            .line(TileLine::new(Some(tone), words));
                    }
                    None => {
                        let line = reach_of(server, &projects, tw);
                        if !line.is_empty() {
                            tile = tile
                                .opens_name(format!("{} {line}", server.name))
                                .line(SharedString::from(line));
                        }
                    }
                }
                tile
            })
        };
        let tile = |lists: &Lists, server: &ServerTileModel| -> AnyElement {
            let mut tile = still(server).moving(lists, {
                let (still, server) = (still.clone(), server.clone());
                move || still(&server)
            });
            if let Some(on_roles) = self.on_roles.clone() {
                let model = server.clone();
                tile = tile.on_change(move |on, window, cx| {
                    let roles = if on { TOOL_ROLES.to_vec() } else { Vec::new() };
                    on_roles(&model, roles, window, cx)
                });
            }
            if self.sheet.is_some() {
                let (set_open, key) = (set_open.clone(), server.id.clone());
                tile = tile.on_open(move |window, cx| set_open(Some(key.clone()), window, cx));
            }
            tile.into_any_element()
        };
        let sorted = |list: Vec<&ServerTileModel>| -> Vec<ServerTileModel> {
            let mut ranked: Vec<(u8, &ServerTileModel)> = list
                .into_iter()
                .map(|server| {
                    (
                        rank(&server_waits(server, &self.agents, self.sync.on)),
                        server,
                    )
                })
                .collect();
            ranked.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()))
            });
            ranked
                .into_iter()
                .map(|(_, server)| server.clone())
                .collect()
        };

        let yours = sorted(
            self.servers
                .iter()
                .filter(|one| one.repository.is_none())
                .collect(),
        );
        let mut repositories: Vec<SharedString> = Vec::new();
        for server in &self.servers {
            if let Some(repository) = &server.repository
                && !repositories.contains(repository)
            {
                repositories.push(repository.clone());
            }
        }
        let repositories: Vec<(SharedString, Vec<ServerTileModel>)> = (repositories.into_iter())
            .map(|project| {
                let theirs = (self.servers.iter())
                    .filter(|one| one.repository.as_ref() == Some(&project))
                    .collect();
                let theirs = sorted(theirs);
                (project, theirs)
            })
            .collect();
        // The tiles move as one, in their own grid and each repository's.
        let keys =
            |list: &[ServerTileModel]| list.iter().map(|one| one.id.clone()).collect::<Vec<_>>();
        let version = std::iter::once((SharedString::from("yours"), keys(&yours)))
            .chain(repositories.iter().map(|(project, theirs)| {
                (SharedString::from(format!("repo-{project}")), keys(theirs))
            }))
            .collect();
        let lists = list_motion(
            (id.clone(), "motion"),
            version,
            MotionOptions::default(),
            window,
            cx,
        );
        let mut body = root;
        if yours.is_empty() {
            let places = self
                .agents
                .iter()
                .map(|agent| ToolPlace {
                    id: agent.id.clone(),
                    name: agent.name.clone(),
                    brand: agent.brand,
                    path: agent.file.clone(),
                })
                .collect();
            let mut none = ToolsEmpty::new(
                (id.clone(), "none"),
                IconName::Plug,
                t.none_title,
                t.none_line,
                level,
            )
            .places(places);
            if let Some(on_add) = on_add.clone() {
                let mut grid = TileGrid::new((id.clone(), "starters"));
                for starter in server_starters() {
                    let on_add = on_add.clone();
                    let picked = starter.clone();
                    grid = grid.child(
                        StarterTile::new(
                            (
                                id.clone(),
                                SharedString::from(format!("starter-{}", starter.name)),
                            ),
                            starter.name.clone(),
                            starts_at(&starter),
                            t.add_starter(&starter.name),
                        )
                        .brand(starter.brand)
                        .on_click(move |window, cx| on_add(Some(&picked), window, cx)),
                    );
                }
                let another = on_add.clone();
                grid = grid.child(
                    AddTile::new((id.clone(), "another"), t.another)
                        .on_click(move |window, cx| another(None, window, cx)),
                );
                none = none
                    .child(TilesKind::new(
                        (id.clone(), "often"),
                        t.often_added,
                        level.below(),
                    ))
                    .child(grid);
            }
            body = body.element(none);
        } else {
            let mut grid = TileGrid::new((id.clone(), "yours"));
            for one in &yours {
                grid = grid.child(tile(&lists, one));
            }
            if let Some(on_add) = on_add.clone() {
                grid = grid.child(
                    AddTile::new((id.clone(), "add"), t.add)
                        .on_click(move |window, cx| on_add(None, window, cx)),
                );
            }
            body = body.element(grid);
        }
        for (project, theirs) in repositories {
            let mut grid =
                TileGrid::new((id.clone(), SharedString::from(format!("repo-{project}"))));
            for one in &theirs {
                grid = grid.child(tile(&lists, one));
            }
            body = body.element(
                ToolGroup::new(
                    (id.clone(), SharedString::from(format!("group-{project}"))),
                    tw.in_repository(&project_name(&self.projects, &project)),
                    level,
                )
                // Among the note's words, as the web's `<code>` is in its line: the line is as tall as the two faces make it.
                .note(Said::Line(vec![Bit::Span(Box::new(
                    el(&STYLES, "code").tag("code").text(MCP_FILE),
                ))]))
                .child(grid),
            );
        }
        let mut outside = ToolGroup::new((id.clone(), "outside"), t.outside, level);
        for part in sync_tiles(
            &id,
            &self.sync,
            &self.agents,
            self.on_sync.clone(),
            Rc::new(move |_, cx| {
                changes_open.update(cx, |open, cx| {
                    *open = true;
                    cx.notify();
                });
            }),
            window,
            cx,
        ) {
            outside = outside.child(part);
        }
        lists.root(body.element(outside)).into_any_element()
    }
}

/// The glyph before an agent's name: its mark, or a plug.
fn agent_mark(agent: Option<&ToolAgentView>, size: f32) -> AnyElement {
    match agent.and_then(|agent| agent.brand) {
        Some(brand) => BrandMark::new(brand).size(size).into_any_element(),
        None => Icon::new(IconName::Plug).size(size).into_any_element(),
    }
}

/// Same servers everywhere, and What it changed while it changed something; the questions on the way on and off.
fn sync_tiles(
    id: &ElementId,
    sync: &ToolSyncModel,
    agents: &[ToolAgentView],
    on_sync: Option<OnSync>,
    on_changes: Do,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let (t, tw) = (
        &words().kit.setup.server_tiles,
        &words().kit.setup.tool_words,
    );
    let asking = window.use_keyed_state((id.clone(), "asking"), cx, |_, _| Asking::Nothing);
    let now = *asking.read(cx);
    let ask = {
        let asking = asking.clone();
        move |to: Asking, cx: &mut App| {
            asking.update(cx, |asking, cx| {
                *asking = to;
                cx.notify();
            });
        }
    };
    let kept: Vec<&ToolSyncChange> = sync
        .changes
        .iter()
        .flatten()
        .filter(|one| !one.undone)
        .collect();
    let added: usize = sync.targets.iter().map(|target| target.adds.len()).sum();
    let names: Vec<&str> = agents.iter().map(|agent| agent.name.as_ref()).collect();

    let toggle = {
        let ask = ask.clone();
        ControlToggle::new(
            (id.clone(), "same"),
            t.same,
            sync.on,
            Icon::new(IconName::Copy).size(16.),
        )
        .class(&STYLES, "tile")
        .line(SharedString::from(if sync.on {
            tw.and(&names)
        } else {
            tw.off.to_owned()
        }))
        .on_change(move |on, _, cx| ask(if on { Asking::On } else { Asking::Off }, cx))
    };
    let mut grid =
        TileGrid::new((id.clone(), "outside-grid")).child(el(&STYLES, "cell").element(toggle));
    if let Some(latest) = kept.first() {
        let title: SharedString = t.changed.into();
        let aside = kept.len().to_string();
        let line = format!("{} · {}", said(latest, agents), latest.at);
        let module_id: ElementId = (id.clone(), "changes").into();
        // As a module does: pressed, it has the focus again as the tiles come back.
        let opened = opening(id, window, cx);
        let focus = focus_handle(&module_id, window, cx);
        if opened.take(&title) {
            focus_where_lost(&focus, window, cx);
        }
        let marked = title.clone();
        let (root, pointer) = Pressable {
            on_click: Some(Rc::new(
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    opened.mark(&marked);
                    on_changes(window, cx)
                },
            )),
            focus: Some(focus),
            ..Pressable::new(
                module_id.clone(),
                format!("{title} {aside} {line}").into(),
                forced::take(Kind::new("button")),
            )
        }
        .build(window, cx);
        grid = grid.child(
            el(&CONTROL, "module opens")
                .tag("button")
                .class(&STYLES, "changes")
                .attr("data-tile", CHANGES)
                // `.opens`' `padding-inline: min(14px, 12%)` is read by the kit's CSS as its 12%. This tile is never
                // under 117px wide (four columns of the grid, or all of them where it is narrow), so its sides are
                // always the 14px, said here until the engine reads `min()`.
                .style("padding-inline", "14px")
                .id(module_id)
                .pointer(pointer)
                .on(root)
                .finish(|module| module.observe().into_any_element())
                .child(
                    el(&CONTROL, "head")
                        .tag("span")
                        .child(el(&CONTROL, "title").tag("span").text(title))
                        .child(el(&CONTROL, "aside").tag("span").text(aside))
                        .child(
                            el(&CONTROL, "chevron")
                                .tag("svg")
                                .styling(Icon::new(IconName::Chevron).size(11.)),
                        ),
                )
                .element(ControlLine::new(None).child(line)),
        );
    }
    let mut parts: Vec<AnyElement> = vec![grid.into_any_element()];
    if let Some(errors) = &sync.errors
        && !errors.is_empty()
    {
        let joined: Vec<&str> = errors.iter().map(|one| one.as_ref()).collect();
        parts.push(Problem::new((id.clone(), "errors"), joined.join(" ")).into_any_element());
    }
    let cancel = |name: &'static str| {
        let ask = ask.clone();
        Button::new((id.clone(), name), t.cancel)
            .variant(ButtonVariant::Quiet)
            .on_click(move |_, _, cx| ask(Asking::Nothing, cx))
            .into_any_element()
    };
    // Each is drawn whether or not it is asked: one answered leaves its copy fading.
    {
        let turn_on = {
            let (ask, on_sync) = (ask.clone(), on_sync.clone());
            Button::new((id.clone(), "turn-on"), t.turn_on)
                .variant(ButtonVariant::Signal)
                .on_click(move |_, window, cx| {
                    ask(Asking::Nothing, cx);
                    if let Some(on_sync) = &on_sync {
                        on_sync(true, false, window, cx);
                    }
                })
        };
        let mut targets = el(&STYLES, "targets")
            .tag("ul")
            .on(div().id((id.clone(), "targets")).role(Role::List))
            .observed();
        for target in &sync.targets {
            let agent = agents.iter().find(|one| one.id == target.agent);
            let adds: Vec<&str> = target.adds.iter().map(|one| one.as_ref()).collect();
            targets = targets.child(
                el(&STYLES, "target")
                    .tag("li")
                    .on(div()
                        .id((
                            id.clone(),
                            SharedString::from(format!("target-{}", target.agent)),
                        ))
                        .role(Role::ListItem))
                    .observed()
                    .child(
                        el(&STYLES, "targetMark")
                            .tag("span")
                            .attr("aria-hidden", "true")
                            .element(agent_mark(agent, 13.)),
                    )
                    .child(
                        el(&STYLES, "targetName")
                            .tag("span")
                            .text(agent.map_or_else(|| target.agent.clone(), |a| a.name.clone())),
                    )
                    .child(
                        el(&STYLES, "targetWhere truncate")
                            .tag("code")
                            .text(target.r#where.clone()),
                    )
                    .child(
                        el(&STYLES, "targetAdds")
                            .tag("span")
                            .text(if adds.is_empty() {
                                t.nothing_to_add.to_owned()
                            } else {
                                t.adds(&tw.and(&adds))
                            }),
                    ),
            );
        }
        let mut leave_list = el(&STYLES, "leaveList")
            .tag("ul")
            .on(div().id((id.clone(), "leaves-list")).role(Role::List))
            .observed();
        for (at, line) in t.leave.iter().enumerate() {
            leave_list = leave_list.child(
                El::new()
                    .tag("li")
                    .on(div()
                        .id((id.clone(), SharedString::from(format!("leave-{at}"))))
                        .role(Role::ListItem))
                    .observed()
                    .text(*line),
            );
        }
        let body = el(&STYLES, "dialogBody").child(targets).child(
            el(&STYLES, "leaves")
                .child(el(&STYLES, "leavesLabel").tag("span").text(t.leaves))
                .child(leave_list)
                .child(el(&STYLES, "quiet").tag("p").text(t.copy)),
        );
        let close = ask.clone();
        parts.push(
            Dialog::new((id.clone(), "keep"), t.keep_title, move |_, cx| {
                close(Asking::Nothing, cx)
            })
            .description(format!("{} {}", t.keep_what, t.keep_later))
            .open(now == Asking::On)
            .width(600.)
            .actions([cancel("cancel"), turn_on.into_any_element()])
            .child(body)
            .into_any_element(),
        );
    }
    {
        let take_back = {
            let (ask, on_sync) = (ask.clone(), on_sync.clone());
            Button::new((id.clone(), "take-back"), t.take_back)
                .variant(ButtonVariant::Quiet)
                .on_click(move |_, window, cx| {
                    ask(Asking::Nothing, cx);
                    if let Some(on_sync) = &on_sync {
                        on_sync(false, true, window, cx);
                    }
                })
        };
        let keep_them = {
            let (ask, on_sync) = (ask.clone(), on_sync.clone());
            Button::new((id.clone(), "keep-them"), t.keep_them).on_click(move |_, window, cx| {
                ask(Asking::Nothing, cx);
                if let Some(on_sync) = &on_sync {
                    on_sync(false, false, window, cx);
                }
            })
        };
        let close = ask.clone();
        parts.push(
            Dialog::new((id.clone(), "stop"), t.off_title, move |_, cx| {
                close(Asking::Nothing, cx)
            })
            .open(now == Asking::Off)
            .description(t.off_what(added as f64))
            .actions([
                cancel("cancel-off"),
                take_back.into_any_element(),
                keep_them.into_any_element(),
            ])
            .into_any_element(),
        );
    }
    parts
}

/// What it changed, opened in place: each change, newest first, with its Undo or Put it back.
fn changes_view(
    id: &ElementId,
    changes: &[ToolSyncChange],
    agents: &[ToolAgentView],
    on_back: Do,
    on_undo: Option<OnUndo>,
    level: HeadingLevel,
) -> El {
    let t = &words().kit.setup.server_tiles;
    let mut list = el(&STYLES, "sheet changeList")
        .tag("ul")
        .on(div().id((id.clone(), "change-list")).role(Role::List))
        .observed();
    for change in changes {
        let words = said(change, agents);
        let mut said_in = el(
            &STYLES,
            if change.undone {
                "changeWords struck"
            } else {
                "changeWords"
            },
        )
        .tag("span");
        if change.undone {
            said_in = said_in.element(VisuallyHidden::new(format!("{}: ", t.undone)));
        }
        said_in = said_in.text(words);
        let mut item = el(&STYLES, "change")
            .tag("li")
            .on(div()
                .id((
                    id.clone(),
                    SharedString::from(format!("change-{}", change.id)),
                ))
                .role(Role::ListItem))
            .observed()
            .child(el(&STYLES, "changeAt").tag("span").text(change.at.clone()))
            .child(said_in);
        item = match (&on_undo, change.undone) {
            (Some(on_undo), false) => {
                let (on_undo, key) = (on_undo.clone(), change.id.clone());
                item.element(
                    LinkButton::new(
                        (
                            id.clone(),
                            SharedString::from(format!("undo-{}", change.id)),
                        ),
                        if change.kind == SyncKind::Copied {
                            t.undo
                        } else {
                            t.put_back
                        },
                    )
                    .on_click(move |_, window, cx| on_undo(&key, window, cx)),
                )
            }
            _ => item.child(El::new().tag("span")),
        };
        list = list.child(item);
    }
    let back = on_back.clone();
    el(&STYLES, "opened")
        .on(div()
            .id((id.clone(), "opened"))
            .on_key_down(escape_back(on_back)))
        .element(
            ControlDetail::new((id.clone(), "changes-detail"), t.changed)
                .heading_level(level)
                .back(words().kit.setup.tool_words.back)
                .on_back(move |_, window, cx| back(window, cx))
                .child(list),
        )
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, rc::Rc, time::Duration};

    use gpui_kit::IntoElement as _;

    use super::{ServerTileModel, ServerTiles, ToolSyncModel};
    use crate::{
        harness::{after, app, frame, named, open, painted, press},
        tool_tiles::ServerSheet,
    };

    /// Removing a server takes its sheet away as it asks, and the dialog with it: it leaves a copy fading, which
    /// answers nothing, and then nothing.
    #[test]
    fn a_dialog_taken_away_with_its_sheet_leaves_a_copy_fading() {
        let figma: ServerTileModel = serde_json::from_value(serde_json::json!({
            "id": "figma", "name": "figma", "runs": "figma", "roles": [], "offIn": [],
            "repository": null, "here": {}, "signIn": {}, "failed": null,
        }))
        .unwrap();
        let servers = Rc::new(RefCell::new(vec![figma]));
        let mut app = app();
        let cx = open(&mut app, move |_, _| {
            let removes = servers.clone();
            let sync = ToolSyncModel {
                on: false,
                targets: Vec::new(),
                changes: None,
                errors: None,
            };
            ServerTiles::new(
                "servers",
                servers.borrow().clone(),
                Vec::new(),
                Vec::new(),
                sync,
            )
            .default_open(Some("figma".into()))
            .sheet(move |server, _| {
                let removes = removes.clone();
                ServerSheet::new("sheet", server.clone(), Vec::new(), Vec::new(), false, None)
                    .on_remove(move |window, _| {
                        removes.borrow_mut().clear();
                        window.refresh();
                    })
                    .into_any_element()
            })
            .into_any_element()
        });
        let button = gpui_kit::Role::Button;
        press("Remove…", cx);
        after(Duration::from_millis(400), cx);
        press("Remove", cx);
        after(Duration::from_millis(40), cx);
        assert!(painted(cx).contains("Remove figma?"));
        assert!(
            named(cx, button, "Remove").is_none(),
            "the copy answers nothing"
        );
        after(Duration::from_millis(200), cx);
        frame(cx);
        assert!(!painted(cx).contains("Remove figma?"));
    }
}
