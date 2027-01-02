//! Dates and times held to what Electron's `Intl` writes, in each locale it ships (`scripts/dates.ts`).

use althar_words::dates::{Day, day, day_in, shipped_for, time, time_in, write_in, written_in};
use jiff::civil::date;

#[test]
fn are_written_as_electron_writes_them() {
    let mut apart = Vec::new();
    for line in include_str!("golden/dates.tsv").lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        let when: Vec<i16> = parts[1]
            .split(' ')
            .map(|one| one.parse().unwrap())
            .collect();
        let at = date(when[0], when[1] as i8, when[2] as i8).at(when[3] as i8, when[4] as i8, 0, 0);
        let ours = [
            day_in(parts[0], at.date(), Day::Month),
            day_in(parts[0], at.date(), Day::LongMonth),
            day_in(parts[0], at.date(), Day::LongMonthYear),
            day_in(parts[0], at.date(), Day::Weekday),
            day_in(parts[0], at.date(), Day::LongWeekday),
            time_in(parts[0], at.time()),
        ];
        if ours != parts[2..] {
            apart.push(format!(
                "{} {}: {ours:?}, not {:?}",
                parts[0],
                parts[1],
                &parts[2..]
            ));
        }
    }
    assert!(
        apart.is_empty(),
        "{} apart:\n{}",
        apart.len(),
        apart.join("\n")
    );
}

/// As Electron gave them for each `LANG` it was started with.
#[test]
fn the_locale_is_the_one_chromium_takes_for_the_system_s_languages() {
    for (system, wanted) in [
        (vec![], "en-US"),
        (vec!["en-US"], "en-US"),
        (vec!["en-GB"], "en-GB"),
        (vec!["en-AU"], "en-GB"),
        (vec!["en-IE"], "en-GB"),
        (vec!["de-DE"], "de"),
        (vec!["de-AT"], "de"),
        (vec!["pt-PT"], "pt-PT"),
        (vec!["hu-HU"], "hu"),
        (vec!["ja-JP"], "ja"),
        (vec!["fr", "en", "en-US"], "fr"),
        (vec!["en-GB", "de-DE"], "en-GB"),
    ] {
        assert_eq!(shipped_for(&system), wanted, "{system:?}");
    }
}

#[test]
fn are_the_words_own_until_the_app_says_the_system_s() {
    let at = date(2026, 12, 5).at(20, 7, 0, 0);
    assert_eq!(
        (day(at.date(), Day::Month), time(at.time())),
        ("5 Dec".into(), "20:07".into())
    );
    write_in("en-US");
    assert_eq!(
        (day(at.date(), Day::Month), time(at.time())),
        ("Dec 5".into(), "8:07 PM".into())
    );
    write_in("tlh");
    assert_eq!(written_in(), "en-US");
}
