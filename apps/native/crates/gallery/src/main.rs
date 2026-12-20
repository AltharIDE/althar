//! The kit's stories, rendered headless for the conformance suite: the native side of
//! `apps/native/conformance/README.md`, as Storybook and `conformance/web/capture.ts` are the web side.
//!
//!   althar-gallery capture [--stories <glob,…>] [--themes light,dark] [--scales 1,2] [--viewport 900x900]
//!                          [--out <dir>]
//!   althar-gallery list
//!
//! Each case is one story in one theme at one scale, written to `<out>/<story id>/<theme>@<scale>/` as `case.json`
//! and `shot.png`.

mod capture;
mod case;
mod frame;
mod roles;
mod stories;
mod storybook;

use std::path::PathBuf;

use althar_kit::Appearance;
use anyhow::{Context as _, Result, bail};

/// What `capture` was asked for.
pub struct Options {
    pub stories: Vec<String>,
    pub themes: Vec<Appearance>,
    pub scales: Vec<f32>,
    pub viewport: (f32, f32),
    pub out: PathBuf,
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("capture") => capture::run(options(args.collect())?),
        Some("list") => {
            for story in stories::all() {
                println!("{}", story.id);
            }
            Ok(())
        }
        _ => bail!(
            "usage: althar-gallery capture [--stories <glob,…>] [--themes light,dark] [--scales 1,2] [--viewport 900x900] [--out <dir>] | list"
        ),
    }
}

fn options(args: Vec<String>) -> Result<Options> {
    let mut options = Options {
        stories: vec!["*".into()],
        themes: vec![Appearance::Light, Appearance::Dark],
        scales: vec![1.],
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
            "--out" => options.out = PathBuf::from(value),
            _ => bail!("unknown option {flag}"),
        }
    }
    Ok(options)
}
