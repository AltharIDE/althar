//! The kit's stories and demo world as `bun run stories` exports them (`data/README.md`): each area's stories read
//! when a story of it is first wanted, each fixture file when a story first refers into it, and their placeholders
//! resolved into what the tree draws ([`resolve`]).

mod resolve;
mod value;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
};

use anyhow::{Context as _, Result, bail};

pub use resolve::Resolver;
pub use value::{Element, ElementKind, FnRef, Instance, Value};

/// The format of the files this reads (`"format"` in a stories file).
const FORMAT: f64 = 1.;

/// How Storybook lays a story out in its frame (`parameters.layout`); the kit's default is padded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// 16 px around, the story as wide as the frame.
    Padded,
    /// In the middle of the frame, 16 px around.
    Centered,
    /// The whole frame.
    Fullscreen,
}

impl Layout {
    /// As `case.json` names it.
    pub fn name(self) -> &'static str {
        match self {
            Layout::Padded => "padded",
            Layout::Centered => "centered",
            Layout::Fullscreen => "fullscreen",
        }
    }
}

/// The meta's component: what a story without a `render` draws, given its args.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentRef {
    pub name: Rc<str>,
    /// Its module, or none where it is a component of the stories file itself (a harness the meta names).
    pub module: Option<Rc<str>>,
    /// The `display` its root has on the web, given the story's args.
    pub display: Option<Rc<str>>,
    /// What of its root's CSS places it among its parent's children, as an element's `placing`.
    pub placing: Option<Rc<str>>,
}

/// One story, as the export writes it; its values not yet resolved (that is [`Resolver`]'s, when it is drawn).
#[derive(Clone, Debug)]
pub struct Story {
    /// Storybook's id: `primitives-kbd--all-states`.
    pub id: String,
    /// The area it is in: the folder of `packages/ui/src` its file is in, and the first word of its id.
    pub area: Rc<str>,
    /// Its stories file, from `packages/ui`: `src/primitives/Kbd/Kbd.stories.tsx`.
    pub file: Rc<str>,
    pub component: Option<ComponentRef>,
    pub args: Value,
    pub defaults: Value,
    /// What its render returns, or null when it renders its component from its args.
    pub render: Value,
    /// What the stories file's own component renders first, where the story is one with no render of its own.
    pub renders: Value,
    /// What each decorator returns, the innermost first.
    pub decorators: Vec<Value>,
    pub layout: Layout,
    /// Whether the story sets the theme to dark itself (`globals: { theme: 'dark' }`): it is then dark whichever
    /// theme the toolbar (and the capture) asks for, as Storybook's story globals win over the toolbar's.
    pub dark: bool,
    pub parameters: Value,
    /// It has a play, which Storybook runs after it renders: the web's capture is where the play leaves it.
    pub play: bool,
}

/// One area's stories file.
#[derive(Debug)]
pub struct Area {
    /// The instant the clock read while the stories were made.
    pub now: String,
    pub stories: Vec<Rc<Story>>,
}

/// The exported data, read as it's needed.
pub struct Data {
    root: PathBuf,
    areas: RefCell<HashMap<String, Rc<Area>>>,
    /// Each fixture file as it is written, by its name (`world/models`).
    files: RefCell<HashMap<String, Rc<Value>>>,
    /// Each fixture referred to, resolved, by its reference (`world/models#/MODEL_LIST/0`).
    fixtures: RefCell<HashMap<Rc<str>, Value>>,
    /// The references being resolved, to meet one inside itself as a cycle rather than without end.
    resolving: RefCell<HashSet<Rc<str>>>,
}

impl Data {
    /// The gallery's own data folder, wherever it is run from.
    pub fn new() -> Data {
        Data::at(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/data")))
    }

    pub fn at(root: &Path) -> Data {
        Data {
            root: root.to_owned(),
            areas: RefCell::default(),
            files: RefCell::default(),
            fixtures: RefCell::default(),
            resolving: RefCell::default(),
        }
    }

    /// The areas that have stories, by their files' names, in order.
    pub fn area_names(&self) -> Result<Vec<String>> {
        let folder = self.root.join("stories");
        let mut names = Vec::new();
        for entry in
            std::fs::read_dir(&folder).with_context(|| format!("reading {}", folder.display()))?
        {
            let path = entry?.path();
            if path
                .extension()
                .is_some_and(|extension| extension == "json")
                && let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
            {
                names.push(stem.to_owned());
            }
        }
        names.sort();
        Ok(names)
    }

    /// An area's stories, read the first time they're asked for.
    pub fn area(&self, name: &str) -> Result<Rc<Area>> {
        if let Some(area) = self.areas.borrow().get(name) {
            return Ok(area.clone());
        }
        let path = self.root.join("stories").join(format!("{name}.json"));
        let file = read(&path)?;
        let mut area =
            area_of(name, &file).with_context(|| format!("reading {}", path.display()))?;
        // What Electron has no counterpart of, and so no story: native's own, written by hand (`own/<area>.json`).
        let own =
            Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/own")).join(format!("{name}.json"));
        if self.root.ends_with("data") && own.is_file() {
            let own = area_of(name, &read(&own)?)
                .with_context(|| format!("reading {}", own.display()))?;
            area.stories.extend(own.stories);
        }
        let area = Rc::new(area);
        self.areas
            .borrow_mut()
            .insert(name.to_owned(), area.clone());
        Ok(area)
    }

    /// A fixture, resolved: `world/models#/MODEL_LIST/0`. One met inside itself is [`Value::Cycle`].
    pub fn fixture(&self, reference: &str) -> Result<Value> {
        if let Some(found) = self.fixtures.borrow().get(reference) {
            return Ok(found.clone());
        }
        let reference: Rc<str> = reference.into();
        if !self.resolving.borrow_mut().insert(reference.clone()) {
            return Ok(Value::Cycle);
        }
        let resolved = self.raw_fixture(&reference).and_then(|raw| {
            Resolver::fixtures(self)
                .value(&raw)
                .with_context(|| format!("resolving {reference}"))
        });
        self.resolving.borrow_mut().remove(&reference);
        let resolved = resolved?;
        self.fixtures
            .borrow_mut()
            .insert(reference, resolved.clone());
        Ok(resolved)
    }

    /// Where a reference points, as the file writes it.
    fn raw_fixture(&self, reference: &str) -> Result<Value> {
        let (file, pointer) = reference.split_once('#').unwrap_or((reference, ""));
        let mut at = (*self.fixture_file(file)?).clone();
        for step in pointer.split('/').skip(1) {
            let step = step.replace("~1", "/").replace("~0", "~");
            // A step can pass through a value written elsewhere, or through an object written as `$object`.
            loop {
                if let Some(Value::String(inner)) = at.get("$fixture") {
                    let inner = inner.clone();
                    at = self.raw_fixture(&inner)?;
                } else if let Some(inner) = at.get("$object") {
                    at = inner.clone();
                } else {
                    break;
                }
            }
            at = match &at {
                Value::Array(items) => step
                    .parse::<usize>()
                    .ok()
                    .and_then(|index| items.get(index).cloned()),
                Value::Object(_) => at.get(&step).cloned(),
                _ => None,
            }
            .with_context(|| format!("{reference}: nothing at {step}"))?;
        }
        Ok(at)
    }

    /// A fixture file as it is written: `world/models`.
    fn fixture_file(&self, name: &str) -> Result<Rc<Value>> {
        if let Some(file) = self.files.borrow().get(name) {
            return Ok(file.clone());
        }
        if name.contains("..") {
            bail!("{name} isn't a fixture file");
        }
        let file = Rc::new(read(
            &self.root.join("fixtures").join(format!("{name}.json")),
        )?);
        self.files
            .borrow_mut()
            .insert(name.to_owned(), file.clone());
        Ok(file)
    }
}

impl Default for Data {
    fn default() -> Data {
        Data::new()
    }
}

/// A fixture file as `bun run stories` wrote it (`home/chrome`), read where the gallery runs and kept: the fixtures
/// are generated and never kept in the repository (`data/.gitignore`), so the gallery builds without them, as CI
/// builds it, and a story that reads one says which is missing.
pub fn fixture_json(name: &str) -> Rc<serde_json::Value> {
    thread_local! {
        static FILES: RefCell<HashMap<String, Rc<serde_json::Value>>> = RefCell::default();
    }
    FILES.with(|files| {
        files
            .borrow_mut()
            .entry(name.to_owned())
            .or_insert_with(|| {
                let path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/data/fixtures"))
                    .join(format!("{name}.json"));
                let text = std::fs::read_to_string(&path).unwrap_or_else(|error| {
                    panic!("{}: {error} (`bun run stories` writes it)", path.display())
                });
                Rc::new(
                    serde_json::from_str(&text)
                        .unwrap_or_else(|error| panic!("{}: {error}", path.display())),
                )
            })
            .clone()
    })
}

fn read(path: &Path) -> Result<Value> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

fn area_of(name: &str, file: &Value) -> Result<Area> {
    if file.get("format").and_then(Value::f64) != Some(FORMAT) {
        bail!("a stories file of format {FORMAT}, which `bun run stories` writes");
    }
    let area: Rc<str> = name.into();
    let stories = file
        .get("stories")
        .and_then(Value::array)
        .context("a stories file has its stories")?
        .iter()
        .map(|story| story_of(&area, story).map(Rc::new))
        .collect::<Result<_>>()?;
    Ok(Area {
        now: file
            .get("now")
            .and_then(Value::str)
            .unwrap_or_default()
            .to_owned(),
        stories,
    })
}

fn story_of(area: &Rc<str>, story: &Value) -> Result<Story> {
    let text = |key: &str| {
        story
            .get(key)
            .and_then(Value::str)
            .with_context(|| format!("a story has its {key}"))
    };
    let id = text("id")?.to_owned();
    let value = |key: &str| story.get(key).cloned().unwrap_or_default();
    let component = story.get("component").and_then(|component| {
        Some(ComponentRef {
            name: component.get("name")?.str()?.into(),
            module: component.get("module").and_then(Value::str).map(Into::into),
            display: component
                .get("display")
                .and_then(Value::str)
                .map(Into::into),
            placing: component
                .get("placing")
                .and_then(Value::str)
                .map(Into::into),
        })
    });
    Ok(Story {
        area: area.clone(),
        file: text("file")?.into(),
        component,
        args: value("args"),
        defaults: value("defaults"),
        render: value("render"),
        renders: value("renders"),
        decorators: story
            .get("decorators")
            .and_then(Value::array)
            .map(<[Value]>::to_vec)
            .unwrap_or_default(),
        layout: match story.get("layout").and_then(Value::str) {
            Some("centered") => Layout::Centered,
            Some("fullscreen") => Layout::Fullscreen,
            _ => Layout::Padded,
        },
        dark: story.get("theme").and_then(Value::str) == Some("dark"),
        parameters: value("parameters"),
        play: story.get("play").and_then(Value::bool).unwrap_or(false),
        id,
    })
}

#[cfg(test)]
mod tests {
    use super::{Data, Value};

    #[test]
    fn reads_an_area_and_follows_its_fixtures() {
        let data = Data::new();
        let area = data.area("primitives").unwrap();
        assert!(
            area.stories
                .iter()
                .any(|story| story.id == "primitives-kbd--all-states")
        );
        assert_eq!(area.now, "2026-12-10T12:00:00.000Z");
        // A fixture that refers into another, resolved through it.
        let mini = data.fixture("world/models#/GPT_MINI").unwrap();
        let efforts = mini.get("efforts").and_then(Value::array).unwrap();
        assert_eq!(efforts.first().and_then(Value::str), Some("Low"));
        assert_eq!(mini.get("name").and_then(Value::str), Some("GPT-5 mini"));
    }
}
