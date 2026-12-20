//! The tokens against the kit's own files, read here apart from the generator: every custom property the kit
//! declares has landed, typed or raw; the dark theme is the full second set the kit's tests say it is; the springs
//! reproduce the `linear()` curves tokens.css samples them as; and colours mix as Chromium paints them.

use std::{collections::BTreeMap, fs};

use althar_tokens::{
    DECLARED, Declared, Easing, Kind, RAW, Source, Theme, Value, reduced_motion, springs,
};

fn kit(path: &str) -> String {
    let file = format!(
        "{}/../../../../packages/ui/{path}",
        env!("CARGO_MANIFEST_DIR")
    );
    fs::read_to_string(&file).unwrap_or_else(|error| panic!("{file}: {error}"))
}

/// A stylesheet's custom properties and their values, comments left out: each `--name: value` that starts a
/// declaration, read with no more than splitting at `{`, `}` and `;`.
fn custom_properties(css: &str) -> BTreeMap<String, String> {
    let mut plain = String::new();
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        plain.push_str(&rest[..start]);
        let end = rest[start..].find("*/").expect("a comment that closes") + start + 2;
        rest = &rest[end..];
    }
    plain.push_str(rest);
    let mut found = BTreeMap::new();
    for piece in plain.split(['{', '}', ';']) {
        let piece = piece.trim();
        if let Some((name, value)) = piece.split_once(':').filter(|_| piece.starts_with("--")) {
            let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(
                found.insert(name.trim().to_owned(), value).is_none(),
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
        Source::Light => Theme::LIGHT.get(one.name),
        Source::Dark => Theme::DARK.get(one.name),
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
            | (Kind::Raw, Value::Raw(_))
    )
}

#[test]
fn every_custom_property_lands_typed_or_raw() {
    let light = custom_properties(&kit("src/styles/tokens.css"));
    let dark = custom_properties(&kit("src/styles/dark.css"));
    let base = custom_properties(&kit("src/styles/base.css"));
    for (source, file) in [
        (Source::Light, &light),
        (Source::Dark, &dark),
        (Source::ReducedMotion, &base),
    ] {
        let landed = declared(source);
        let names: Vec<&str> = landed.iter().map(|one| one.name).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(
            sorted,
            file.keys().map(String::as_str).collect::<Vec<_>>(),
            "{source:?}'s names"
        );
        let raw = landed.iter().filter(|one| one.kind == Kind::Raw).count();
        let typed = landed.len() - raw;
        assert_eq!(
            typed + raw,
            file.len(),
            "{source:?}: {typed} typed and {raw} raw"
        );
        assert_eq!(raw, RAW.iter().filter(|one| one.source == source).count());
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
    for one in RAW {
        assert!(
            DECLARED
                .iter()
                .any(|it| it.name == one.name && it.source == one.source && it.kind == Kind::Raw)
        );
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
        let (paper, night) = (Theme::LIGHT.get(name), Theme::DARK.get(name));
        assert!(
            paper == night || light[name].starts_with("var("),
            "{name} differs at night: {paper:?}, {night:?}"
        );
    }
    // What night sets has a value in both themes, of one kind: the parts only night sets take their light look.
    for one in declared(Source::Dark) {
        let (paper, night) = (
            Theme::LIGHT.get(one.name).unwrap(),
            Theme::DARK.get(one.name).unwrap(),
        );
        assert_eq!(
            std::mem::discriminant(&paper),
            std::mem::discriminant(&night),
            "{}",
            one.name
        );
    }
}

#[test]
fn the_springs_sample_as_the_linear_curves_tokens_css_carries() {
    let mut sampled = Vec::new();
    for &(spring, curve, time) in springs::SAMPLED {
        let made = spring.easing(springs::POINTS);
        assert_eq!(
            Theme::LIGHT.get(time),
            Some(Value::Duration(made.duration)),
            "{time}"
        );
        let Some(Value::Easing(Easing::Linear(points))) = Theme::LIGHT.get(curve) else {
            panic!("{curve} isn't a linear() easing");
        };
        assert_eq!(points.len(), springs::POINTS + 1, "{curve}");
        for (i, point) in points.iter().enumerate() {
            let along = i as f32 / springs::POINTS as f32;
            assert!(
                (point.input - along).abs() < 1e-6,
                "{curve}'s point {i} is at {}",
                point.input
            );
            assert!(
                (point.output - made.values[i]).abs() < 1e-4,
                "{curve}'s point {i}: {} and {}",
                point.output,
                made.values[i]
            );
            // and the spring itself, unrounded, to within the rounding
            assert!(
                (point.output - spring.sample(along)).abs() < 1e-4,
                "{curve}'s point {i}"
            );
        }
        sampled.push(curve);
    }
    // Every linear() in tokens.css is one of the springs.
    for one in declared(Source::Light)
        .iter()
        .filter(|one| one.kind == Kind::Easing)
    {
        if let Some(Value::Easing(Easing::Linear(_))) = Theme::LIGHT.get(one.name) {
            assert!(
                sampled.contains(&one.name),
                "{} is a linear() no spring makes",
                one.name
            );
        }
    }
}

#[test]
fn mixes_colours_as_chromium_paints_them() {
    // What Chromium paints for these mixes, read back off a canvas: the kit's tests/tokens.test.ts.
    for (name, colour, painted) in [
        ("--signal-paper", Theme::DARK.signal_paper, [45, 42, 45]),
        ("--hover-paper", Theme::DARK.hover_paper, [55, 52, 47]),
        ("--live-step", Theme::DARK.live_step, [130, 140, 237]),
    ] {
        let [r, g, b, a] = colour.bytes();
        for (got, want) in [r, g, b].into_iter().zip(painted) {
            assert!(
                got.abs_diff(want) <= 1,
                "{name} is {:?}, Chromium paints {painted:?}",
                [r, g, b]
            );
        }
        assert_eq!(a, 255, "{name}");
    }
    // A wash of a colour with transparent keeps the colour, at the share's alpha.
    assert_eq!(Theme::DARK.frost, Theme::DARK.paper.alpha(0.84));
    assert_eq!(Theme::DARK.n_1_clear, Theme::DARK.n_1.alpha(0.0));
}
