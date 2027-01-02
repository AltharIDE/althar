//! A setting's values: what each takes, whether one still holds, and what of a map moved.

use std::cmp::Ordering;

use althar_kit::js;
use althar_record::json::Json;

/// A value's text with its keys in order, as an agent reads it (`stable`).
pub fn stable(value: &Json) -> String {
    sorted(value).text()
}

fn sorted(value: &Json) -> Json {
    match value {
        Json::List(items) => Json::List(items.iter().map(sorted).collect()),
        Json::Fields(fields) => {
            let mut fields: Vec<_> = (fields.iter())
                .map(|(key, value)| (key.clone(), sorted(value)))
                .collect();
            fields.sort_by(|(a, _), (b, _)| match js::by_language(a, b) {
                Ordering::Equal => js::by_units(a, b),
                order => order,
            });
            Json::Fields(fields)
        }
        value => value.clone(),
    }
}

/// Whether two are the same, whatever the order of their keys.
pub fn same(a: &Json, b: &Json) -> bool {
    a.canonical() == b.canonical()
}

/// How a setting that is a map is changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Map {
    /// It names only the keys it changes; the rest stay.
    #[default]
    Named,
    /// So, and none takes a key away, as one that was absent is.
    Forgets,
    /// It names the keys it changes, each with the whole of its value.
    Each,
    /// It is given whole, so a key left out is taken out. Any value that is no map is so.
    Whole,
}

/// Whether a setting still holds what a change left it: its value now is the one given. A map that names only the fields it
/// changes holds while those do, at any depth, whatever the others became (a repository's role, while its change target moved
/// on); one given whole, or any other value, holds only as it is.
pub fn holds(map: Map, now: Option<&Json>, given: &Json) -> bool {
    match (map, now, given) {
        (Map::Named | Map::Forgets | Map::Each, Some(Json::Fields(_)), Json::Fields(given)) => {
            given
                .iter()
                .all(|(key, value)| match now.and_then(|now| now.get(key)) {
                    Some(there) => holds(Map::Named, Some(there), value),
                    None => map == Map::Forgets && *value == Json::Null,
                })
        }
        (_, now, given) => same(now.unwrap_or(&Json::Null), given),
    }
}

/// Of a setting's value now, what a change left of it names: the whole of it, or of a map changed only in part its keys alone.
pub fn named(map: Map, now: &Json, given: &Json) -> Json {
    let (Json::Fields(_), Json::Fields(given)) = (now, given) else {
        return now.clone();
    };
    if map == Map::Whole {
        return now.clone();
    }
    let of = |(key, value): &(String, Json)| match now.get(key) {
        Some(there) => Some((key.clone(), named(Map::Named, there, value))),
        None => (map == Map::Forgets).then(|| (key.clone(), Json::Null)),
    };
    Json::Fields(given.iter().filter_map(of).collect())
}

/// What moved between two values of a setting, as it was and as it is: none where nothing did. Of a map changed only in part,
/// the keys that moved alone, at any depth, so Undo puts back no other's; one that was absent is none.
pub fn moved(map: Map, before: &Json, after: &Json) -> Option<(Json, Json)> {
    if same(before, after) {
        return None;
    }
    let (Json::Fields(was), Json::Fields(now)) = (before, after) else {
        return Some((before.clone(), after.clone()));
    };
    if map == Map::Whole {
        return Some((before.clone(), after.clone()));
    }
    let inner = match map {
        Map::Each => Map::Whole,
        _ => Map::Named,
    };
    let gone = was.iter().filter(|(key, _)| after.get(key).is_none());
    let (mut from, mut to) = (Vec::new(), Vec::new());
    for (key, _) in now.iter().chain(gone) {
        let of = |value: &Json| value.get(key).cloned().unwrap_or(Json::Null);
        if let Some((was, now)) = moved(inner, &of(before), &of(after)) {
            from.push((key.clone(), was));
            to.push((key.clone(), now));
        }
    }
    Some((Json::Fields(from), Json::Fields(to)))
}

/// What a setting takes.
#[derive(Clone, Debug)]
pub enum Takes {
    Switch,
    Words,
    /// One of these words.
    One(Vec<&'static str>),
    /// One of these numbers.
    Number(&'static [i64]),
    /// A whole number from the first to the last.
    Within(i64, i64),
    List(Box<Takes>),
    /// By name, each taking the same.
    Named(Box<Takes>),
    /// An object of these, each needed or not; what else it is given is left out.
    Parts(Vec<Part>),
    OrNone(Box<Takes>),
}

#[derive(Clone, Debug)]
pub struct Part {
    pub key: &'static str,
    pub takes: Takes,
    pub needed: bool,
}

impl Takes {
    pub fn list(of: Takes) -> Self {
        Self::List(Box::new(of))
    }

    pub fn named(of: Takes) -> Self {
        Self::Named(Box::new(of))
    }

    pub fn or_none(self) -> Self {
        Self::OrNone(Box::new(self))
    }

    /// A value as it takes it; none for one it doesn't.
    pub fn read(&self, given: &Json) -> Option<Json> {
        let fits = match (self, given) {
            (Self::OrNone(_), Json::Null) => true,
            (Self::OrNone(of), given) => return of.read(given),
            (Self::Switch, Json::Bool(_)) | (Self::Words, Json::Text(_)) => true,
            (Self::One(words), Json::Text(word)) => words.contains(&word.as_str()),
            (Self::Number(numbers), Json::Number(number)) => {
                numbers.iter().any(|one| *one as f64 == *number)
            }
            (Self::Within(from, to), Json::Number(number)) => {
                number.fract() == 0.0 && (*from as f64..=*to as f64).contains(number)
            }
            (Self::List(of), Json::List(items)) => {
                let items: Option<_> = items.iter().map(|one| of.read(one)).collect();
                return items.map(Json::List);
            }
            (Self::Named(of), Json::Fields(fields)) => {
                let read = |(key, one): &(String, Json)| Some((key.clone(), of.read(one)?));
                let fields: Option<_> = fields.iter().map(read).collect();
                return fields.map(Json::Fields);
            }
            (Self::Parts(parts), Json::Fields(_)) => {
                let mut read = Vec::new();
                for part in parts {
                    match given.get(part.key) {
                        Some(one) => read.push((part.key.to_owned(), part.takes.read(one)?)),
                        None if part.needed => return None,
                        None => {}
                    }
                }
                return Some(Json::Fields(read));
            }
            _ => false,
        };
        fits.then(|| given.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::super::sections::section_of;
    use super::*;

    fn json(text: &str) -> Json {
        Json::parse(text).unwrap()
    }

    fn moves(map: Map, before: &str, after: &str) -> Option<(String, String)> {
        let (from, to) = moved(map, &json(before), &json(after))?;
        Some((stable(&from), stable(&to)))
    }

    #[test]
    fn a_map_named_in_part_holds_while_what_it_named_does() {
        let now = json(r#"{"a":{"role":"docs","changeTarget":"fork"},"b":{"role":"other"}}"#);
        let given = json(r#"{"a":{"role":"docs"}}"#);
        assert!(holds(Map::Named, Some(&now), &given));
        assert!(!holds(Map::Whole, Some(&now), &given));
        assert!(!holds(
            Map::Each,
            Some(&now),
            &json(r#"{"a":{"role":"other"}}"#)
        ));
        // One taken away is there no more, as null says.
        let gone = json(r#"{"c":null}"#);
        assert!(holds(Map::Forgets, Some(&now), &gone));
        assert!(!holds(Map::Named, Some(&now), &gone));
        assert!(!holds(Map::Named, None, &json("true")));
        assert!(holds(Map::Named, None, &json("null")));
    }

    #[test]
    fn only_what_moved_is_kept_to_put_back() {
        let of = |from: &str, to: &str| Some((from.to_owned(), to.to_owned()));
        assert_eq!(
            moves(
                Map::Named,
                r#"{"a":{"x":1,"y":2},"b":3}"#,
                r#"{"b":3,"a":{"y":2,"x":4}}"#
            ),
            of(r#"{"a":{"x":1}}"#, r#"{"a":{"x":4}}"#)
        );
        assert_eq!(
            moves(Map::Whole, r#"{"a":1,"b":3}"#, r#"{"a":2,"b":3}"#),
            of(r#"{"a":1,"b":3}"#, r#"{"a":2,"b":3}"#)
        );
        assert_eq!(
            moves(Map::Forgets, "{}", r#"{"a":"low"}"#),
            of(r#"{"a":null}"#, r#"{"a":"low"}"#)
        );
        assert_eq!(
            moves(Map::Named, r#"{"a":1,"b":2}"#, r#"{"b":2,"a":1}"#),
            None
        );
        assert_eq!(moves(Map::Named, "3", "5"), of("3", "5"));
    }

    #[test]
    fn a_value_is_read_as_its_screen_takes_it() {
        let read = |section: &str, key: &str, given: &str| {
            let field = section_of(section).unwrap().field(key).unwrap();
            field.takes.read(&json(given)).map(|read| stable(&read))
        };
        assert_eq!(read("project/general", "ink", "\"mauve\""), None);
        assert_eq!(read("althar/tasks", "countdown", "11"), None);
        assert_eq!(
            read("althar/tasks", "countdown", "10").as_deref(),
            Some("10")
        );
        assert_eq!(read("althar/this-mac", "agentsAtOnce", "1.5"), None);
        assert_eq!(read("althar/this-mac", "agentsAtOnce", "17"), None);
        assert_eq!(read("project/rules", "never", r#"["deploy","all"]"#), None);
        assert_eq!(read("project/rules", "leadsReachWeb", "\"true\""), None);
        assert_eq!(
            read("project/tasks", "end", "null").as_deref(),
            Some("null")
        );
    }
}
