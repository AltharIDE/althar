//! The export's placeholders (`data/README.md`, "Values") resolved into plain values to draw: a fixture to its value,
//! an arg to the story's, a date to its ISO string, a set to an array, a map to an array of its entries, infinity to
//! itself, an escaped object to the object; and what only the tree can draw (an element, a function, where a
//! decorator puts its story, a default written as code, an instance) set apart as values of their own.

use std::rc::Rc;

use anyhow::{Context as _, Result, bail};

use super::{Data, Element, ElementKind, FnRef, Instance, Value};

/// Resolves a story's values, or a fixture's.
pub struct Resolver<'a> {
    data: &'a Data,
    /// The story's args, over its component's defaults, for `$arg`; none in a fixture.
    args: Option<&'a Value>,
}

impl<'a> Resolver<'a> {
    /// For a fixture, which names no arg.
    pub fn fixtures(data: &'a Data) -> Resolver<'a> {
        Resolver { data, args: None }
    }

    /// For a story whose args (resolved, over its defaults) are `args`.
    pub fn story(data: &'a Data, args: &'a Value) -> Resolver<'a> {
        Resolver {
            data,
            args: Some(args),
        }
    }

    /// `raw` resolved; `undefined` as null.
    pub fn value(&self, raw: &Value) -> Result<Value> {
        Ok(self.resolve(raw)?.unwrap_or(Value::Null))
    }

    /// `raw` resolved, or `None` for `undefined`, which an object leaves out.
    fn resolve(&self, raw: &Value) -> Result<Option<Value>> {
        let entries = match raw {
            Value::Array(items) => {
                return Ok(Some(Value::Array(
                    items
                        .iter()
                        .map(|item| self.value(item))
                        .collect::<Result<Vec<_>>>()?
                        .into(),
                )));
            }
            Value::Object(entries) => entries,
            _ => return Ok(Some(raw.clone())),
        };
        let Some((tag, inner)) = entries.first().filter(|(key, _)| key.starts_with('$')) else {
            return self.object(entries).map(Some);
        };
        let text = || inner.str().with_context(|| format!("{tag} names a string"));
        Ok(Some(match &**tag {
            "$fixture" => self.data.fixture(text()?)?,
            "$arg" => {
                let name = text()?;
                match self.args.and_then(|args| args.get(name)) {
                    Some(arg) => arg.clone(),
                    None => return Ok(None),
                }
            }
            "$date" => match inner {
                Value::String(iso) => Value::String(iso.clone()),
                _ => Value::Null,
            },
            "$set" => self.value(inner)?,
            "$map" => self.value(inner)?,
            "$undefined" => return Ok(None),
            "$number" => Value::Number(match text()? {
                "Infinity" => f64::INFINITY,
                "-Infinity" => f64::NEG_INFINITY,
                _ => f64::NAN,
            }),
            "$object" => match inner {
                Value::Object(own) => self.object(own)?,
                _ => bail!("$object holds an object"),
            },
            "$element" => Value::Element(Rc::new(self.element(entries)?)),
            "$fn" => Value::Fn(Rc::new(FnRef {
                name: text()?.into(),
                mock: raw.get("mock").and_then(Value::bool).unwrap_or(false),
                module: raw.get("module").and_then(Value::str).map(Into::into),
            })),
            "$story" => Value::Story(match raw.get("props") {
                Some(Value::Object(props)) => match self.object(props)? {
                    Value::Object(props) => Some(props),
                    _ => None,
                },
                _ => None,
            }),
            "$code" => Value::Code(text()?.into()),
            "$instance" => Value::Instance(Rc::new(Instance {
                class: text()?.into(),
                fields: raw
                    .get("fields")
                    .map(|fields| self.value(fields))
                    .transpose()?,
            })),
            "$thrown" => Value::Thrown(inner.str().unwrap_or_default().into()),
            "$cycle" => Value::Cycle,
            _ => Value::Opaque(entries.clone()),
        }))
    }

    /// A plain object, each value resolved, `undefined` left out.
    fn object(&self, entries: &[(Rc<str>, Value)]) -> Result<Value> {
        let mut resolved = Vec::with_capacity(entries.len());
        for (key, value) in entries {
            if let Some(value) = self.resolve(value)? {
                resolved.push((key.clone(), value));
            }
        }
        Ok(Value::object(resolved))
    }

    fn element(&self, entries: &[(Rc<str>, Value)]) -> Result<Element> {
        let raw = Value::Object(entries.into());
        let name = raw
            .get("$element")
            .and_then(Value::str)
            .context("$element names its component")?;
        let kind = if let Some(module) = raw.get("module").and_then(Value::str) {
            ElementKind::Component(module.into())
        } else if raw.get("local").and_then(Value::bool) == Some(true) {
            ElementKind::Local(
                raw.get("renders")
                    .map(|renders| self.value(renders))
                    .transpose()?,
            )
        } else {
            ElementKind::Html
        };
        Ok(Element {
            name: name.into(),
            kind,
            props: match raw.get("props") {
                Some(props) => self.value(props)?,
                None => Value::object(Vec::new()),
            },
            display: raw.get("display").and_then(Value::str).map(Into::into),
            placing: raw.get("placing").and_then(Value::str).map(Into::into),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Resolver;
    use crate::data::{Data, ElementKind, Value};

    fn json(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn resolves_each_placeholder() {
        let data = Data::new();
        let args = json(r#"{ "items": [1, 2], "label": "Save" }"#);
        let resolver = Resolver::story(&data, &args);
        let value = resolver
            .value(&json(
                r#"{
                    "model": { "$fixture": "world/models#/MODEL_LIST/1" },
                    "items": { "$arg": "items" },
                    "missing": { "$arg": "nothing" },
                    "gone": { "$undefined": true },
                    "when": { "$date": "2026-12-10T00:00:00.000Z" },
                    "never": { "$date": null },
                    "seen": { "$set": ["a", "b"] },
                    "byKey": { "$map": [["a", 1]] },
                    "far": { "$number": "-Infinity" },
                    "escaped": { "$object": { "$ref": "kept", "inner": { "$arg": "label" } } },
                    "list": [{ "$undefined": true }, 3],
                    "onClick": { "$fn": "onClick", "mock": true },
                    "size": { "$code": "SIZES.medium" }
                }"#,
            ))
            .unwrap();
        let model = value.get("model").unwrap();
        assert_eq!(
            model.get("name").and_then(Value::str),
            Some("Claude Sonnet 5")
        );
        // The fixture it shares with another is resolved through the reference.
        assert_eq!(
            model
                .get("efforts")
                .and_then(Value::array)
                .map(<[Value]>::len),
            Some(4)
        );
        assert_eq!(value.get("items"), Some(&json("[1, 2]")));
        assert_eq!(value.get("missing"), None);
        assert_eq!(value.get("gone"), None);
        assert_eq!(
            value.get("when").and_then(Value::str),
            Some("2026-12-10T00:00:00.000Z")
        );
        assert_eq!(value.get("never"), Some(&Value::Null));
        assert_eq!(value.get("seen"), Some(&json(r#"["a", "b"]"#)));
        assert_eq!(value.get("byKey"), Some(&json(r#"[["a", 1]]"#)));
        assert_eq!(value.get("far"), Some(&Value::Number(f64::NEG_INFINITY)));
        let escaped = value.get("escaped").unwrap();
        assert_eq!(escaped.get("$ref").and_then(Value::str), Some("kept"));
        assert_eq!(escaped.get("inner").and_then(Value::str), Some("Save"));
        assert_eq!(value.get("list"), Some(&json("[null, 3]")));
        match value.get("onClick") {
            Some(Value::Fn(function)) => assert!(function.mock && &*function.name == "onClick"),
            other => panic!("a function, not {other:?}"),
        }
        assert_eq!(value.get("size"), Some(&Value::Code("SIZES.medium".into())));
    }

    #[test]
    fn keeps_elements_for_the_tree() {
        let data = Data::new();
        let args = json(r#"{ "children": "↵" }"#);
        let value = Resolver::story(&data, &args)
            .value(&json(
                r#"{ "$element": "Kbd", "module": "src/primitives/Kbd/Kbd.tsx",
                     "props": { "children": { "$arg": "children" } } }"#,
            ))
            .unwrap();
        let element = value.element().unwrap();
        assert_eq!(&*element.name, "Kbd");
        assert_eq!(element.module(), Some("src/primitives/Kbd/Kbd.tsx"));
        assert_eq!(
            element.props.get("children").and_then(Value::str),
            Some("↵")
        );
        let local = Resolver::story(&data, &args)
            .value(&json(r#"{ "$element": "Row", "local": true, "props": {}, "renders": { "$element": "div", "props": {} } }"#))
            .unwrap();
        assert!(matches!(
            &local.element().unwrap().kind,
            ElementKind::Local(Some(_))
        ));
    }
}
