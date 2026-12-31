//! What an agent sends a service by a raw call, without what looks like a credential in its words (`rawWithoutSecrets`,
//! packages/runtime/src/coordinator/tools/integrationSupport.ts): in the texts of its body and its variables, however deep, of
//! its path's query, and of its GraphQL document, whose own words are left as they are written.

use althar_connectors::products::escapes::decode_component;
use althar_kit::js::{encode_uri_component, patterns};
use althar_record::json::Json;
use althar_rt_store::redact::redact_in_prose;

patterns! {
    /// A name in a path's query, and what it is given: where Trello takes a comment's words.
    GIVEN = new(r"([?&][^=&#]*=)([^&#]*)");
    /// A comment of a GraphQL document, and the texts it holds: a block's, and a line's.
    HELD = new(r#"#[^\n]*|"""(?:\\"""|[\s\S])*?"""|"(?:\\.|[^"\\\n])*""#);
}

/// A value without what looks like a credential in its texts, however deep; the rest of it as it is.
pub(super) fn without_secrets(value: &Json) -> Json {
    match value {
        Json::Text(text) => Json::Text(redact_in_prose(text)),
        Json::List(all) => Json::List(all.iter().map(without_secrets).collect()),
        Json::Fields(fields) => {
            let fields = fields.iter();
            Json::Fields(
                fields
                    .map(|(name, value)| (name.clone(), without_secrets(value)))
                    .collect(),
            )
        }
        other => other.clone(),
    }
}

/// A path the same, in what its query's names are given; one with nothing to take out stays as written.
fn path_without_secrets(path: &str) -> String {
    GIVEN.replace_each::<3>(path, |[all, name, value]| {
        let (all, value) = (all.unwrap_or_default(), value.unwrap_or_default());
        let said = decode_component(&value.replace('+', " "));
        let without = said.as_deref().map(redact_in_prose);
        match without.filter(|without| said.as_ref() != Some(without)) {
            None => all.to_owned(),
            Some(without) => {
                format!(
                    "{}{}",
                    name.unwrap_or_default(),
                    encode_uri_component(&without)
                )
            }
        }
    })
}

/// A GraphQL document the same, in the texts it holds; nothing of it but a text is touched.
fn query_without_secrets(query: &str) -> String {
    HELD.replace_each::<1>(query, |[text]| {
        let text = text.unwrap_or_default();
        if text.starts_with('#') {
            return text.to_owned();
        }
        let block = text.strip_prefix("\"\"\"");
        if let Some(block) = block.and_then(|block| block.strip_suffix("\"\"\"")) {
            return format!("\"\"\"{}\"\"\"", redact_in_prose(block));
        }
        let Ok(said) = serde_json::from_str::<String>(text) else {
            return text.to_owned();
        };
        let without = redact_in_prose(&said);
        match without == said {
            true => text.to_owned(),
            false => Json::Text(without).text(),
        }
    })
}

/// A raw call as its service gets it: its fields in the order they were given.
pub(super) fn raw_without_secrets(request: &Json) -> Json {
    let fields = request.fields().unwrap_or_default().iter();
    let cleaned = fields.map(|(name, value)| {
        let cleaned = match (name.as_str(), value) {
            ("path", Json::Text(path)) => Json::Text(path_without_secrets(path)),
            ("query", Json::Text(query)) => Json::Text(query_without_secrets(query)),
            ("body" | "variables", value) => without_secrets(value),
            (_, value) => value.clone(),
        };
        (name.clone(), cleaned)
    });
    Json::Fields(cleaned.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What reads as a credential by its header's name, and is none.
    const SECRET: &str = "Authorization: Basic made-up-for-a-test";

    #[test]
    fn a_document_s_texts_are_cleaned_and_nothing_else_of_it() {
        let query = format!(
            "# {SECRET}\nmutation {{ a(b: \"{SECRET}\", c: \"plain \\u0041\", d: \"\"\"{SECRET}\"\"\", e: \"\") }}"
        );
        let clean = redact_in_prose(SECRET);
        assert_ne!(clean, SECRET);
        let expected = format!(
            "# {SECRET}\nmutation {{ a(b: \"{clean}\", c: \"plain \\u0041\", d: \"\"\"{clean}\"\"\", e: \"\") }}"
        );
        assert_eq!(query_without_secrets(&query), expected);
    }

    #[test]
    fn a_path_is_cleaned_only_where_its_query_holds_one() {
        let path = "/cards/1/actions/comments?text=It+is%20done&x=%zz#part";
        assert_eq!(path_without_secrets(path), path);
        let held = format!("/cards?text={}&y=1", encode_uri_component(SECRET));
        let clean = encode_uri_component(&redact_in_prose(SECRET));
        assert_eq!(
            path_without_secrets(&held),
            format!("/cards?text={clean}&y=1")
        );
    }

    #[test]
    fn a_body_is_cleaned_however_deep_in_its_order() {
        let given =
            format!(r#"{{"method":"POST","body":{{"b":[1,{{"a":"{SECRET}"}}],"a":null}}}}"#);
        let clean = raw_without_secrets(&Json::parse(&given).unwrap()).text();
        assert_eq!(clean, given.replace(SECRET, &redact_in_prose(SECRET)));
    }
}
