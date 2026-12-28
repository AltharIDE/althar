//! JSON as JavaScript writes it: what a refusal quotes of an input, and what a reading of one is compared by.

use althar_rules::json::Json;

/// `JSON.stringify(value)`: an object's fields in the order `Object.keys` has them, and a number that is none as null.
pub fn written(value: &Json) -> String {
    let mut out = String::new();
    write(value, &mut out);
    out
}

fn write(value: &Json, out: &mut String) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
        Json::Number(value) if value.is_finite() => {
            out.push_str(ryu_js::Buffer::new().format_finite(*value));
        }
        Json::Number(_) => out.push_str("null"),
        Json::String(text) => out.push_str(&quoted(text)),
        Json::Array(items) => {
            out.push('[');
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                write(item, out);
            }
            out.push(']');
        }
        Json::Object(fields) => {
            out.push('{');
            for (at, (name, value)) in fields.entries().into_iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                out.push_str(&quoted(name));
                out.push(':');
                write(value, out);
            }
            out.push('}');
        }
    }
}

/// A text in quotes, as `JSON.stringify` writes it, which serde_json does alike.
pub fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// `String(value)`, as a template writes a value that may be anything.
pub fn said(value: &Json) -> String {
    match value {
        Json::String(text) => text.clone(),
        Json::Object(_) => "[object Object]".to_owned(),
        // A list is its items with commas between, and nothing for one that is null.
        Json::Array(items) => {
            let items: Vec<String> = (items.iter())
                .map(|item| match item {
                    Json::Null => String::new(),
                    item => said(item),
                })
                .collect();
            items.join(",")
        }
        Json::Number(value) => ryu_js::Buffer::new().format(*value).to_owned(),
        value => written(value),
    }
}

/// An object's fields made one after another, as a reading answers them.
#[derive(Default)]
pub struct Fields(Vec<(String, Json)>);

impl Fields {
    /// With this field too.
    pub fn with(mut self, name: &str, value: impl Into<Made>) -> Self {
        self.put(name.to_owned(), value.into().0);
        self
    }

    /// With this field where there is a value for it: one JavaScript has as undefined is left out.
    pub fn with_some(self, name: &str, value: Option<impl Into<Made>>) -> Self {
        match value {
            Some(value) => self.with(name, value),
            None => self,
        }
    }

    /// Puts a field in, in place of one of its name.
    pub fn put(&mut self, name: String, value: Json) {
        match self.0.iter_mut().find(|(key, _)| *key == name) {
            Some(field) => field.1 = value,
            None => self.0.push((name, value)),
        }
    }

    /// The object they make.
    pub fn object(self) -> Json {
        Json::Object(self.0.into_iter().collect())
    }
}

/// A value a field is given, from Rust's own.
pub struct Made(Json);

impl From<Json> for Made {
    fn from(value: Json) -> Self {
        Self(value)
    }
}
impl From<&str> for Made {
    fn from(value: &str) -> Self {
        Self(Json::String(value.to_owned()))
    }
}
impl From<String> for Made {
    fn from(value: String) -> Self {
        Self(Json::String(value))
    }
}
impl From<bool> for Made {
    fn from(value: bool) -> Self {
        Self(Json::Bool(value))
    }
}
impl From<f64> for Made {
    fn from(value: f64) -> Self {
        Self(Json::Number(value))
    }
}
/// None is null: what a reading leaves out goes through `with_some`.
impl<T: Into<Made>> From<Option<T>> for Made {
    fn from(value: Option<T>) -> Self {
        Self(value.map_or(Json::Null, |value| value.into().0))
    }
}
impl From<Vec<String>> for Made {
    fn from(value: Vec<String>) -> Self {
        Self(Json::Array(value.into_iter().map(Json::String).collect()))
    }
}
