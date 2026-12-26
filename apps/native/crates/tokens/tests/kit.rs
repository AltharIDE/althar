//! The tokens against Chromium and the kit's own files, read here apart from the generator.
//!
//! tests/chromium.json is what Chromium makes of every token in each theme, read as the kit's modules read it
//! (apps/native/scripts/tokensGolden.ts writes it), and each token here is held to it to the unit: a colour by the
//! bytes it paints over white and over black, a shadow field by field, an easing sampled as a transition runs it.
//! Besides: the kit's stylesheets are the ones both were written from; every custom property the kit declares has
//! landed, typed; dark is the full second set the kit's tests say it is; a part is read where the kit's modules read
//! it, and its light look follows the tokens a sheet sets again, as inside EdgeSheet's `.ink`; colours change as
//! Chromium's transitions draw them; and the springs make the `linear()` curves tokens.css carries.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    sync::OnceLock,
    time::Duration,
};

use althar_tokens::{
    DECLARED, Declared, Easing, Filter, Gradient, GradientStop, Kind, PARTS, Rgba, SOURCES, Scheme,
    Shadow, Source, Theme, Value, motion, reduced_motion, springs,
};
use serde_json::Value as Json;

fn repo(path: &str) -> String {
    let file = format!("{}/../../../../{path}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&file).unwrap_or_else(|error| panic!("{file}: {error}"))
}

fn kit(path: &str) -> String {
    repo(&format!("packages/ui/{path}"))
}

/// What Chromium computes of the tokens: tests/chromium.json.
fn chromium() -> &'static Json {
    static GOLDEN: OnceLock<Json> = OnceLock::new();
    GOLDEN.get_or_init(|| {
        serde_json::from_str(include_str!("chromium.json")).expect("chromium.json is JSON")
    })
}

const SCHEMES: [(Scheme, &str); 2] = [(Scheme::Light, "light"), (Scheme::Dark, "dark")];

/* ---- The sources ---------------------------------------------------------------------------------------------- */

/// A stylesheet as the generator hashes it: its comments left out and each run of space made one.
fn plain(css: &str) -> String {
    let mut bare = String::new();
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        let Some(end) = rest[start + 2..].find("*/") else {
            break;
        };
        bare.push_str(&rest[..start]);
        rest = &rest[start + 2 + end + 2..];
    }
    bare.push_str(rest);
    let mut out = String::with_capacity(bare.len());
    let mut space = false;
    for char in bare.chars() {
        if matches!(char, ' ' | '\t' | '\n' | '\x0c' | '\r') {
            space = true;
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(char);
    }
    out.trim().to_owned()
}

/// FNV-1a, 64 bits, as the generator hashes a stylesheet.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[test]
fn the_kits_stylesheets_are_those_the_tokens_and_the_golden_file_were_written_from() {
    for &(file, hash) in SOURCES {
        assert_eq!(
            fnv(&plain(&repo(file))),
            hash,
            "{file} has changed since generated.rs was written: run `bun apps/native/scripts/tokens.ts`"
        );
    }
    let golden = chromium()["sources"]
        .as_object()
        .expect("chromium.json names what it was read from");
    for &(file, _) in SOURCES {
        assert!(
            golden.contains_key(file),
            "chromium.json wasn't read from {file}"
        );
    }
    for (file, hash) in golden {
        let hash = u64::from_str_radix(hash.as_str().expect("a hash"), 16).expect("a hash in hex");
        assert_eq!(
            fnv(&plain(&repo(file))),
            hash,
            "{file} has changed since chromium.json was written: run `bun apps/native/scripts/tokensGolden.ts`"
        );
    }
}

/* ---- What lands ----------------------------------------------------------------------------------------------- */

/// A stylesheet's custom properties and their values, comments left out: each `--name: value` that starts a
/// declaration, read with no more than splitting at `{`, `}` and `;`.
fn custom_properties(css: &str) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for piece in plain(css).split(['{', '}', ';']) {
        let piece = piece.trim();
        if let Some((name, value)) = piece.split_once(':').filter(|_| piece.starts_with("--")) {
            assert!(
                found
                    .insert(name.trim().to_owned(), value.trim().to_owned())
                    .is_none(),
                "{name} is declared twice"
            );
        }
    }
    found
}

fn declared(source: Source) -> Vec<&'static Declared> {
    DECLARED.iter().filter(|one| one.source == source).collect()
}

/// The value a declaration resolves to where it is declared.
fn value_of(one: &Declared) -> Option<Value> {
    match one.source {
        Source::Light => Theme::light().get(one.name),
        Source::Dark => Theme::dark().get(one.name),
        Source::ReducedMotion => reduced_motion::get(one.name),
    }
}

fn holds(kind: Kind, value: Value) -> bool {
    matches!(
        (kind, value),
        (Kind::Colour | Kind::Channels, Value::Colour(_))
            | (Kind::Length, Value::Length(_))
            | (Kind::Percent, Value::Percent(_))
            | (Kind::Number, Value::Number(_))
            | (Kind::Z, Value::Z(_))
            | (Kind::Duration, Value::Duration(_))
            | (Kind::Easing, Value::Easing(_))
            | (Kind::Fonts, Value::Fonts(_))
            | (Kind::Shadows, Value::Shadows(_))
            | (Kind::Clamp, Value::Clamp(_))
            | (Kind::Filters, Value::Filters(_))
            | (Kind::Gradient, Value::Gradient(_))
    )
}

#[test]
fn every_custom_property_lands_typed() {
    for (source, file) in [
        (Source::Light, "src/styles/tokens.css"),
        (Source::Dark, "src/styles/dark.css"),
        (Source::ReducedMotion, "src/styles/base.css"),
    ] {
        let landed = declared(source);
        let mut names: Vec<&str> = landed.iter().map(|one| one.name).collect();
        names.sort_unstable();
        let css = custom_properties(&kit(file));
        assert_eq!(
            names,
            css.keys().map(String::as_str).collect::<Vec<_>>(),
            "{file}'s names"
        );
        for one in landed {
            let value =
                value_of(one).unwrap_or_else(|| panic!("{} ({source:?}) has no value", one.name));
            assert!(
                holds(one.kind, value),
                "{} is a {:?} but holds {value:?}",
                one.name,
                one.kind
            );
        }
    }
}

/// The names the kit's own token test holds the same in every theme (its `SAME_IN_EVERY_THEME`).
fn same_in_every_theme() -> Vec<String> {
    let test = kit("tests/tokens.test.ts");
    let start = test
        .find("const SAME_IN_EVERY_THEME = new Set([")
        .expect("the kit's test names what is the same in every theme");
    let list = &test[start..start + test[start..].find("])").expect("the list closes")];
    list.lines()
        .map(str::trim)
        .filter(|line| line.starts_with("'--"))
        .map(|line| line.trim_end_matches(',').trim_matches('\'').to_owned())
        .collect()
}

fn carries_colour(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Colour | Kind::Channels | Kind::Shadows | Kind::Gradient
    )
}

#[test]
fn dark_sets_every_colour_again_but_what_is_the_same_in_every_theme() {
    let same = same_in_every_theme();
    assert!(
        same.len() > 20,
        "read {} names from the kit's test",
        same.len()
    );
    let light = custom_properties(&kit("src/styles/tokens.css"));
    let is_dark = |name: &str| declared(Source::Dark).iter().any(|one| one.name == name);

    for one in declared(Source::Light) {
        let kept = same.iter().any(|name| name == one.name);
        if carries_colour(one.kind) {
            assert!(
                kept || is_dark(one.name),
                "{} is a colour of paper that night doesn't set",
                one.name
            );
        } else {
            assert!(
                !is_dark(one.name),
                "{} isn't a colour, yet night sets it",
                one.name
            );
        }
    }
    for name in &same {
        assert!(
            light.contains_key(name),
            "{name} is named the same in every theme, but tokens.css has no such token"
        );
        assert!(
            !is_dark(name),
            "{name} is the same in every theme, yet night sets it"
        );
        // Either it is one value in both, or it follows another token that differs.
        let (paper, night) = (Theme::light().get(name), Theme::dark().get(name));
        assert!(
            paper == night || light[name].starts_with("var("),
            "{name} differs at night: {paper:?}, {night:?}"
        );
    }
    // What night sets has a value in both themes, of one kind: the parts only night sets take their light look.
    for one in declared(Source::Dark) {
        let (paper, night) = (
            Theme::light().get(one.name).unwrap(),
            Theme::dark().get(one.name).unwrap(),
        );
        assert_eq!(
            std::mem::discriminant(&paper),
            std::mem::discriminant(&night),
            "{}",
            one.name
        );
    }
}

/* ---- The parts ------------------------------------------------------------------------------------------------ */

/// Every `*.module.css` of the kit, plain, by its path from packages/ui/src.
fn modules() -> BTreeMap<String, String> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, String>) {
        for entry in fs::read_dir(dir).expect("a folder of the kit's") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                walk(&path, root, out);
            } else if path.to_string_lossy().ends_with(".module.css") {
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(name, plain(&fs::read_to_string(&path).expect("a module")));
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../packages/ui/src");
    let mut out = BTreeMap::new();
    walk(&root, &root, &mut out);
    out
}

/// The start of `text`, through the parenthesis that closes the first it opens.
fn balanced(text: &str) -> &str {
    let mut depth = 0;
    for (i, char) in text.char_indices() {
        match char {
            '(' => depth += 1,
            ')' if depth == 1 => return &text[..=i],
            ')' => depth -= 1,
            _ => {}
        }
    }
    panic!("{text} doesn't close");
}

/// Where the kit's modules read a part: each `var(--part, its light look)`, and each property that takes it whole
/// (`--alias: var(--part)`), with where that is read in turn.
fn readings(modules: &BTreeMap<String, String>, part: &str) -> BTreeSet<(String, String)> {
    let mut found = BTreeSet::new();
    let mut names = vec![part.to_owned()];
    while let Some(name) = names.pop() {
        let read = format!("var({name}");
        for (module, css) in modules {
            for (at, _) in css.match_indices(&read) {
                let after = &css[at + read.len()..];
                if after.starts_with(',') {
                    found.insert((module.clone(), balanced(&css[at..]).to_owned()));
                } else if after.starts_with(')') {
                    let start = css[..at].rfind(['{', ';']).map_or(0, |i| i + 1);
                    let declaration = css[start..=at + read.len()].trim();
                    let alias = declaration.split(':').next().unwrap_or_default().trim();
                    assert!(
                        alias.starts_with("--") && declaration == format!("{alias}: var({name})"),
                        "{module} reads {name} with no light look: {declaration}"
                    );
                    found.insert((module.clone(), declaration.to_owned()));
                    names.push(alias.to_owned());
                }
            }
        }
    }
    found
}

#[test]
fn each_part_is_read_as_the_kits_modules_read_it() {
    let modules = modules();
    assert!(
        modules.len() > 50,
        "read {} of the kit's modules",
        modules.len()
    );
    for part in PARTS {
        let listed: BTreeSet<(String, String)> = part
            .read
            .iter()
            .map(|&(module, text)| (module.to_owned(), text.to_owned()))
            .collect();
        assert_eq!(
            readings(&modules, part.name),
            listed,
            "where the kit reads {}",
            part.name
        );
        for (module, text) in &listed {
            if let Some(look) = text.strip_prefix(&format!("var({}, ", part.name)) {
                assert_eq!(
                    &look[..look.len() - 1],
                    part.light,
                    "{module} reads {}",
                    part.name
                );
            }
        }
    }
    // Every token only night sets is one of them.
    for one in declared(Source::Dark) {
        if !declared(Source::Light)
            .iter()
            .any(|light| light.name == one.name)
        {
            assert!(
                PARTS.iter().any(|part| part.name == one.name),
                "{} is only set at night, yet isn't a part",
                one.name
            );
        }
    }
}

/* ---- Against Chromium ----------------------------------------------------------------------------------------- */

const WHITE: Rgba = Rgba::hex(0xffffff);
const BLACK: Rgba = Rgba::hex(0x000000);

fn number(json: &Json) -> f64 {
    json.as_f64()
        .unwrap_or_else(|| panic!("{json} isn't a number"))
}

fn floats<const N: usize>(json: &Json) -> [f64; N] {
    let list: Vec<f64> = json
        .as_array()
        .expect("a list")
        .iter()
        .map(number)
        .collect();
    list.try_into()
        .unwrap_or_else(|list| panic!("{list:?} isn't {N} long"))
}

fn list(json: &Json) -> &Vec<Json> {
    json.as_array()
        .unwrap_or_else(|| panic!("{json} isn't a list"))
}

fn close(at: &str, got: f64, want: f64, within: f64) {
    assert!(
        (got - want).abs() <= within,
        "{at} is {got}, where Chromium has {want}"
    );
}

/// A colour as Chromium keeps it: its alpha to a hundred-thousandth (a legacy colour's in a byte, as Chromium keeps
/// and paints it), each channel to half a unit of a byte, and whether it is a legacy colour, which decides how a
/// change to it is drawn; and where chromium.json has them, the very bytes it paints over white and over black.
///
/// A clear colour's channels aren't held to Chromium's: it computes them as 0, which is never seen, as it draws a
/// change premultiplied; the crate keeps those of the colour it is a clear copy of, for GPUI, which draws a gradient
/// unpremultiplied (`a_clear_colour_keeps_its_channels_for_a_fade`).
fn check_colour(at: &str, got: Rgba, want: &Json) {
    let [r, g, b, a] = floats(&want["rgba"]);
    let text = &want["text"];
    close(&format!("{at}'s alpha"), f64::from(got.a), a, 1e-5);
    assert_eq!(
        got.legacy,
        want["legacy"] == true,
        "{at} is {got:?}: Chromium keeps {text} as a legacy colour or not"
    );
    if a == 0.0 {
        return;
    }
    for (channel, got, want) in [("red", got.r, r), ("green", got.g, g), ("blue", got.b, b)] {
        close(
            &format!("{at}'s {channel}"),
            f64::from(got),
            want,
            0.5 / 255.0 + 1e-6,
        );
    }
    for (ground, under) in [("white", WHITE), ("black", BLACK)] {
        if let Some(painted) = want.get(ground) {
            let painted: Vec<u8> = floats::<3>(painted)
                .iter()
                .map(|&byte| byte as u8)
                .collect();
            assert_eq!(
                got.over(under).to_vec(),
                painted,
                "{at} over {ground}: Chromium paints {text} so"
            );
        }
    }
}

fn check_shadow(at: &str, got: &Shadow, want: &Json) {
    for (field, got) in [
        ("x", got.x),
        ("y", got.y),
        ("blur", got.blur),
        ("spread", got.spread),
    ] {
        close(
            &format!("{at}'s {field}"),
            f64::from(got),
            number(&want[field]),
            1e-6,
        );
    }
    assert_eq!(
        got.inset,
        want["inset"] == true,
        "{at}: whether it is inset"
    );
    check_colour(&format!("{at}'s colour"), got.colour, &want["colour"]);
}

fn check_filter(at: &str, got: &Filter, want: &Json) {
    match got {
        Filter::Blur(sigma) => close(at, f64::from(*sigma), number(&want["blur"]), 1e-6),
        Filter::Saturate(by) => close(at, f64::from(*by), number(&want["saturate"]), 1e-6),
        Filter::Opacity(by) => close(at, f64::from(*by), number(&want["opacity"]), 1e-6),
        Filter::DropShadow(shadow) => check_shadow(at, shadow, &want["dropShadow"]),
    }
}

fn check_stop(at: &str, got: GradientStop, want: &Json) {
    check_colour(at, got.colour, &want["colour"]);
    close(
        &format!("{at}'s place"),
        f64::from(got.at),
        number(&want["at"]),
        1e-6,
    );
}

/// A token's value against what Chromium computes of it, by the kind chromium.json read it as.
fn check(at: &str, got: Value, want: &Json) {
    let kind = want["kind"].as_str().expect("a kind");
    match (kind, got) {
        ("Colour" | "Channels", Value::Colour(colour)) => check_colour(at, colour, want),
        ("Length", Value::Length(value))
        | ("Percent", Value::Percent(value))
        | ("Number", Value::Number(value)) => {
            close(at, f64::from(value), number(&want["value"]), 1e-6);
        }
        ("Z", Value::Z(value)) => close(at, f64::from(value), number(&want["value"]), 0.0),
        ("Duration", Value::Duration(value)) => {
            close(
                at,
                value.as_secs_f64() * 1000.0,
                number(&want["value"]),
                1e-6,
            );
        }
        ("Easing", Value::Easing(easing)) => {
            let samples = list(&want["samples"]);
            assert_eq!(samples.len(), 100, "{at}'s samples");
            for (i, sample) in samples.iter().enumerate() {
                let t = i as f32 / samples.len() as f32;
                close(
                    &format!("{at} at {t}"),
                    f64::from(easing.sample(t)),
                    number(sample),
                    1e-5,
                );
            }
        }
        ("Fonts", Value::Fonts(fonts)) => {
            let want: Vec<&str> = list(&want["fonts"])
                .iter()
                .map(|font| font.as_str().unwrap())
                .collect();
            assert_eq!(fonts, want.as_slice(), "{at}");
        }
        ("Shadows", Value::Shadows(shadows)) => {
            let want = list(&want["shadows"]);
            assert_eq!(shadows.len(), want.len(), "{at}: {shadows:?}");
            for (i, (got, want)) in shadows.iter().zip(want).enumerate() {
                check_shadow(&format!("{at}'s shadow {i}"), got, want);
            }
        }
        ("Clamp", Value::Clamp(clamp)) => {
            for width in list(&want["at"]) {
                let [width, px] = floats(width);
                close(
                    &format!("{at} {width} wide"),
                    f64::from(clamp.at(width as f32)),
                    px,
                    1e-3,
                );
            }
        }
        ("Filters", Value::Filters(filters)) => {
            let want = list(&want["filters"]);
            assert_eq!(filters.len(), want.len(), "{at}: {filters:?}");
            for (i, (got, want)) in filters.iter().zip(want).enumerate() {
                check_filter(&format!("{at}'s filter {i}"), got, want);
            }
        }
        ("Gradient", Value::Gradient(gradient)) => {
            close(
                &format!("{at}'s angle"),
                f64::from(gradient.angle),
                number(&want["angle"]),
                1e-6,
            );
            let stops = list(&want["stops"]);
            assert_eq!(stops.len(), 2, "{at}: GPUI draws a gradient of two stops");
            check_stop(&format!("{at}'s first stop"), gradient.from, &stops[0]);
            check_stop(&format!("{at}'s last stop"), gradient.to, &stops[1]);
        }
        _ => panic!(
            "{at} is {got:?} here, where Chromium has a {kind}: {}",
            want["text"]
        ),
    }
}

#[test]
fn every_token_is_what_chromium_computes() {
    let names: BTreeSet<&str> = DECLARED
        .iter()
        .filter(|one| one.source != Source::ReducedMotion)
        .map(|one| one.name)
        .collect();
    for (scheme, key) in SCHEMES {
        let golden = chromium()[key]
            .as_object()
            .expect("a theme of chromium.json");
        assert_eq!(
            golden.keys().map(String::as_str).collect::<BTreeSet<_>>(),
            names,
            "the tokens {key}"
        );
        let theme = Theme::of(scheme);
        for (name, want) in golden {
            let got = theme
                .get(name)
                .unwrap_or_else(|| panic!("{name} has no value {key}"));
            check(&format!("{name} {key}"), got, want);
        }
    }
}

#[test]
fn reduced_motion_is_what_chromium_computes() {
    let golden = chromium()["reduced"]
        .as_object()
        .expect("chromium.json's reduced motion");
    let names: BTreeSet<&str> = declared(Source::ReducedMotion)
        .iter()
        .map(|one| one.name)
        .collect();
    assert_eq!(
        golden.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        names
    );
    for (name, want) in golden {
        let got = reduced_motion::get(name).unwrap_or_else(|| panic!("{name} has no value"));
        check(&format!("{name} with less motion"), got, want);
    }
}

/// A value as chromium.json has it, to set a token to.
fn value(want: &Json) -> Value {
    fn colour(want: &Json) -> Rgba {
        let [r, g, b, a] = floats::<4>(&want["rgba"]).map(|channel| channel as f32);
        if want["legacy"] == true {
            Rgba::new(r, g, b, a)
        } else {
            Rgba::mixed(r, g, b, a)
        }
    }
    fn shadow(want: &Json) -> Shadow {
        let [x, y, blur, spread] =
            ["x", "y", "blur", "spread"].map(|field| number(&want[field]) as f32);
        Shadow {
            x,
            y,
            blur,
            spread,
            colour: colour(&want["colour"]),
            inset: want["inset"] == true,
        }
    }
    let float = || number(&want["value"]) as f32;
    match want["kind"].as_str().expect("a kind") {
        "Colour" | "Channels" => Value::Colour(colour(want)),
        "Length" => Value::Length(float()),
        "Percent" => Value::Percent(float()),
        "Number" => Value::Number(float()),
        "Z" => Value::Z(float() as i32),
        "Duration" => Value::Duration(Duration::from_secs_f64(number(&want["value"]) / 1000.0)),
        "Shadows" => Value::Shadows(
            list(&want["shadows"])
                .iter()
                .map(shadow)
                .collect::<Vec<_>>()
                .leak(),
        ),
        "Fonts" => Value::Fonts(
            list(&want["fonts"])
                .iter()
                .map(|font| &*font.as_str().expect("a font").to_owned().leak())
                .collect::<Vec<_>>()
                .leak(),
        ),
        "Gradient" => {
            let stops = list(&want["stops"]);
            let stop = |want: &Json| GradientStop {
                colour: colour(&want["colour"]),
                at: number(&want["at"]) as f32,
            };
            Value::Gradient(Gradient {
                angle: number(&want["angle"]) as f32,
                from: stop(&stops[0]),
                to: stop(&stops[1]),
            })
        }
        kind => panic!(
            "chromium.json has no whole {kind} to set a token to: {}",
            want["text"]
        ),
    }
}

/// EdgeSheet's `.ink` sets tokens again for what it holds, and sets nine parts back to `initial`, so that there they
/// take their light look in either theme, from what `.ink` set. A theme with the same set and unset reads each part,
/// and each token `.ink` sets, as Chromium reads it inside `.ink`.
#[test]
fn a_part_follows_the_tokens_a_sheet_sets_again() {
    let ink = &chromium()["ink"];
    let names = |key: &str| {
        list(&ink[key])
            .iter()
            .map(|name| name.as_str().expect("a name"))
            .collect::<Vec<_>>()
    };
    for (scheme, key) in SCHEMES {
        let golden = ink[key].as_object().expect("a theme of .ink");
        let mut inside = *Theme::of(scheme);
        for name in names("initial") {
            assert!(
                inside.unset(name),
                "{name} isn't a part, to set back to its light look"
            );
        }
        for name in names("declared") {
            assert!(
                inside.set(name, value(&golden[name])),
                "{name} can't be set to {}",
                golden[name]["text"]
            );
        }
        let mut followed = 0;
        for (name, want) in golden {
            let got = inside
                .get(name)
                .unwrap_or_else(|| panic!("{name} has no value"));
            check(&format!("{name} {key}, inside .ink"), got, want);
            if PARTS.iter().any(|part| part.name == name)
                && Theme::of(scheme).get(name) != Some(got)
            {
                followed += 1;
            }
        }
        assert!(
            followed >= 4,
            "only {followed} parts read differently inside .ink {key}"
        );
    }
}

#[test]
fn colours_change_as_chromium_draws_a_transition() {
    for (scheme, key) in SCHEMES {
        let theme = Theme::of(scheme);
        for change in list(&chromium()["changes"][key]) {
            let [from, to] = ["from", "to"].map(|end| change[end].as_str().expect("a token"));
            let [start, end] = [from, to].map(|name| match theme.get(name) {
                Some(Value::Colour(colour)) => colour,
                other => panic!("{name} is {other:?}, not a colour"),
            });
            for at in list(&change["at"]) {
                let t = number(&at["t"]) as f32;
                let got = start.interpolate(end, t);
                let what = format!(
                    "{from} to {to} {key}, at {t}: {got:?}, where Chromium has {}",
                    at["text"]
                );
                assert_eq!(
                    got.legacy,
                    at["legacy"] == true,
                    "{what}: drawn in sRGB or Oklab"
                );
                let [r, g, b, a] = floats(&at["rgba"]);
                // Chromium keeps a legacy colour partway in bytes, alpha too; the crate keeps it whole, for GPUI.
                for (got, want) in [(got.r, r), (got.g, g), (got.b, b), (got.a, a)] {
                    assert!(
                        (f64::from(got) - want).abs() <= 0.5 / 255.0 + 1e-6,
                        "{what}"
                    );
                }
            }
        }
    }
}

/// A colour washed to nothing keeps its channels at alpha 0: `color-mix(in srgb, var(--n-1) 0%, transparent)` is n-1
/// made clear, and a part whose light look is `transparent` is its night look made clear. Chromium computes such a
/// colour's channels as 0, which is never seen, as it draws a change premultiplied; GPUI draws a gradient
/// unpremultiplied, where a fade to black made clear would darken on its way, and a fade to the colour made clear
/// looks as Chromium's does.
#[test]
fn a_clear_colour_keeps_its_channels_for_a_fade() {
    for theme in [Theme::light(), Theme::dark()] {
        for (clear, colour) in [(theme.n_1_clear, theme.n_1), (theme.n_2_clear, theme.n_2)] {
            assert_eq!(clear.a, 0.0);
            assert_eq!([clear.r, clear.g, clear.b], [colour.r, colour.g, colour.b]);
        }
    }
    let (paper, night) = (Theme::light(), Theme::dark());
    for (clear, colour) in [
        (paper.logo_edge(), night.logo_edge()),
        (paper.face_edge(), night.face_edge()),
    ] {
        assert_eq!(clear.a, 0.0);
        assert_eq!([clear.r, clear.g, clear.b], [colour.r, colour.g, colour.b]);
    }
    // A wash of a colour with transparent keeps the colour, at the share's alpha.
    assert_eq!(
        night.frost,
        Rgba::mixed(night.paper.r, night.paper.g, night.paper.b, 0.84)
    );
}

/* ---- The springs ---------------------------------------------------------------------------------------------- */

#[test]
fn the_springs_sample_as_the_linear_curves_tokens_css_carries() {
    let mut sampled = Vec::new();
    for &(spring, curve, time) in springs::SAMPLED {
        let made = spring.easing(springs::POINTS);
        assert_eq!(made.duration, spring.duration());
        assert_eq!(
            Theme::light().get(time),
            Some(Value::Duration(made.duration)),
            "{time}"
        );
        let Some(Value::Easing(Easing::Linear(points))) = Theme::light().get(curve) else {
            panic!("{curve} isn't a linear() easing");
        };
        assert_eq!(points.len(), springs::POINTS + 1, "{curve}");
        let ms = made.duration.as_secs_f64() * 1000.0;
        for (i, (point, made)) in points.iter().zip(&made.points).enumerate() {
            assert!(
                (point.input - made.input).abs() < 1e-6,
                "{curve}'s point {i} is at {}",
                point.input
            );
            assert!(
                (point.output - made.output).abs() < 1e-6,
                "{curve}'s point {i}: {} and {}",
                point.output,
                made.output
            );
            // and the spring itself, unrounded, to within the rounding
            if i < springs::POINTS {
                let unrounded =
                    motion::spring(ms * f64::from(point.input), spring.response, spring.damping);
                assert!(
                    (f64::from(point.output) - unrounded).abs() < 1e-4,
                    "{curve}'s point {i}"
                );
            }
        }
        sampled.push(curve);
    }
    // Every linear() in tokens.css is one of the springs.
    for one in declared(Source::Light)
        .iter()
        .filter(|one| one.kind == Kind::Easing)
    {
        if let Some(Value::Easing(Easing::Linear(_))) = Theme::light().get(one.name) {
            assert!(
                sampled.contains(&one.name),
                "{} is a linear() no spring makes",
                one.name
            );
        }
    }
}
