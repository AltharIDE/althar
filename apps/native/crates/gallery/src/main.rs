//! The kit's stories, rendered headless for the conformance suite: the native side of
//! `apps/native/conformance/README.md`, as Storybook and `conformance/web/capture.ts` are the web side. Every story is
//! drawn from the exported data (`crates/gallery/data`) through what each area registers (`stories/<area>`).
//!
//!   althar-gallery capture [--stories <glob,…>] [--themes light,dark] [--scales 1,2] [--viewport 900x900]
//!                          [--variants none,reduced] [--out <dir>]
//!   althar-gallery list [--missing | --ported | --json] [--stories <glob,…>]
//!
//! Each case is one story in one theme at one scale, written to `<out>/<story id>/<theme>@<scale>/` as `case.json`
//! and `shot.png`. `capture` draws only the stories that lack nothing, and says why it skips the rest; `list` lists
//! every story, `--ported` those that lack nothing, and `--missing` each of the others with what it lacks, then how
//! many lack each thing and how far each area is.

mod capture;
mod case;
mod data;
mod frame;
mod motion;
mod plays;
#[cfg(all(test, target_os = "linux"))]
mod sized;
mod stories;
mod storybook;
mod tree;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use althar_kit::Appearance;
use anyhow::{Context as _, Result, bail};

/// What `capture` was asked for.
pub struct Options {
    pub stories: Vec<String>,
    pub themes: Vec<Appearance>,
    pub scales: Vec<f32>,
    /// With reduced motion, as well as or instead of without: the README's `reduced` variant, the only one drawn yet.
    pub reduced: Vec<bool>,
    pub viewport: (f32, f32),
    /// Every story with its scrollbars, not only those about them, as the web's `--scrollbars shown` has them.
    pub scrollbars: bool,
    pub out: PathBuf,
}

const USAGE: &str = "usage: althar-gallery capture [--stories <glob,…>] [--themes light,dark] [--scales 1,2] \
                     [--viewport 900x900] [--variants none,reduced] [--scrollbars shown] \
                     [--out <dir>] | list [--missing | --ported | --json] [--stories <glob,…>]";

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("capture") => capture::run(options(args.collect())?),
        Some("list") => list(args.collect()),
        _ => bail!(USAGE),
    }
}

/// Which stories `list` lists.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Listing {
    All,
    Ported,
    Missing,
    /// Each story as a line of JSON, for the ledger (`bun run ledger`): its id, area, file, whether it has a play,
    /// and what it lacks to be ported.
    Json,
}

fn list(args: Vec<String>) -> Result<()> {
    let mut listing = Listing::All;
    let mut patterns = vec!["*".to_owned()];
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--missing" => listing = Listing::Missing,
            "--ported" => listing = Listing::Ported,
            "--json" => listing = Listing::Json,
            "--stories" => {
                patterns = args
                    .next()
                    .context("--stories needs a value")?
                    .split(',')
                    .map(|pattern| pattern.trim().to_owned())
                    .filter(|pattern| !pattern.is_empty())
                    .collect()
            }
            _ => bail!(USAGE),
        }
    }
    let data = data::Data::new();
    let selected = stories::select(&data, &patterns)?;
    if listing == Listing::All {
        for story in &selected {
            println!("{}", story.id);
        }
        return Ok(());
    }
    if listing == Listing::Json {
        for story in &selected {
            let lacks: Vec<String> = stories::lacks(&data, story)
                .iter()
                .map(ToString::to_string)
                .collect();
            let line = serde_json::json!({
                "id": story.id,
                "area": &*story.area,
                "file": &*story.file,
                "play": story.play,
                "lacks": lacks,
            });
            println!("{line}");
        }
        return Ok(());
    }
    // Per area: how many stories, how many ported; per thing lacked: how many stories lack it.
    let mut areas: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut lacked: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut plays = 0;
    for story in &selected {
        let lacks = stories::lacks(&data, story);
        let area = areas.entry(story.area.to_string()).or_default();
        area.0 += 1;
        if lacks.is_empty() {
            area.1 += 1;
            plays += usize::from(story.play);
            if listing == Listing::Ported {
                println!("{}", story.id);
            }
            continue;
        }
        if listing == Listing::Missing {
            let said: Vec<String> = lacks.iter().map(ToString::to_string).collect();
            println!("{}: {}", story.id, said.join("; "));
        }
        for lack in lacks {
            lacked
                .entry(lack.to_string())
                .or_default()
                .insert(story.id.clone());
        }
    }
    let (total, ported) = areas.values().fold((0, 0), |(total, ported), area| {
        (total + area.0, ported + area.1)
    });
    println!();
    println!(
        "{ported} of {total} stories ported, {} not; {plays} of those ported have a play",
        total - ported
    );
    println!();
    println!("by area (ported of all):");
    for (area, (all, ported)) in &areas {
        println!("  {area}: {ported} of {all}");
    }
    if listing == Listing::Missing && !lacked.is_empty() {
        println!();
        println!("by what is missing (stories that lack it):");
        let mut by_count: Vec<(&String, usize)> = lacked
            .iter()
            .map(|(what, stories)| (what, stories.len()))
            .collect();
        by_count.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        for (what, count) in by_count {
            println!("  {count:5}  {what}");
        }
    }
    Ok(())
}

fn options(args: Vec<String>) -> Result<Options> {
    let mut options = Options {
        stories: vec!["*".into()],
        themes: vec![Appearance::Light, Appearance::Dark],
        scales: vec![1.],
        reduced: vec![false],
        scrollbars: false,
        viewport: (900., 900.),
        // The suite's own folder, wherever the gallery is run from.
        out: PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../conformance/out/native"
        )),
    };
    let mut args = args.into_iter();
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .with_context(|| format!("{flag} needs a value"))?;
        let list = || {
            value
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
        };
        match flag.as_str() {
            "--stories" => options.stories = list().collect(),
            "--themes" => {
                options.themes = list()
                    .map(|theme| match theme.as_str() {
                        "light" => Ok(Appearance::Light),
                        "dark" => Ok(Appearance::Dark),
                        _ => bail!("a theme is light or dark, not {theme}"),
                    })
                    .collect::<Result<_>>()?
            }
            "--scales" => {
                options.scales = list()
                    .map(|scale| {
                        scale
                            .parse::<f32>()
                            .with_context(|| format!("a scale is a number, not {scale}"))
                    })
                    .collect::<Result<_>>()?
            }
            "--viewport" => {
                let (width, height) = value
                    .split_once('x')
                    .context("a viewport is <width>x<height>")?;
                options.viewport = (width.parse()?, height.parse()?);
            }
            "--variants" => {
                options.reduced = list()
                    .map(|variant| match variant.as_str() {
                        "none" => Ok(false),
                        "reduced" => Ok(true),
                        other => {
                            bail!("the gallery draws the variants none and reduced, not {other}")
                        }
                    })
                    .collect::<Result<_>>()?
            }
            "--scrollbars" => options.scrollbars = value == "shown",
            "--out" => options.out = PathBuf::from(value),
            _ => bail!("unknown option {flag}"),
        }
    }
    Ok(options)
}
