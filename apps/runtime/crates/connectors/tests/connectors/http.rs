//! Calls to a service as an adapter makes them, over a stand-in of its network.

use althar_connectors::http::Http;
use althar_connectors::shape::{Misread, Shape, needed};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::replay::{Case, Play, Stage, Step, ended, ok, read};

/// HTTP to one service.
pub struct Calls(Http);

impl Calls {
    pub fn new(stage: &Stage, case: &Case) -> Self {
        let options = &case.input.options;
        let http = Http::new(read(&options["product"]), &stage.options(options));
        let http = if options["headers"].is_object() {
            http.with_headers(&[("x-api", "1")])
        } else {
            http
        };
        Self(if options["freeWhenUnchanged"] == json!(true) {
            http.free_when_unchanged()
        } else {
            http
        })
    }
}

/// What the tests read an answer as: an object with a `name`, as `{ name: Schema.String }` says of it.
struct Named(String);

/// One with a `viewer` in it that has a name.
struct Viewer(Named);

macro_rules! object_with {
    ($($shape:ident: $field:literal;)*) => {
        $(impl Shape for $shape {
            fn named() -> String {
                "object".to_owned()
            }

            fn is(value: &Value) -> bool {
                value.is_object()
            }

            fn inside(value: &Value) -> Result<Self, Misread> {
                needed(value.as_object().expect("an object"), $field).map(Self)
            }
        })*
    };
}

object_with! {
    Named: "name";
    Viewer: "viewer";
}

impl Play for Calls {
    fn play<'a>(&'a self, step: &'a Step) -> BoxFuture<'a, Option<Value>> {
        let input = &step.input;
        let text = |at: usize| input[at].as_str().expect("a text");
        let named = |Named(name)| json!({ "name": name });
        Box::pin(async move {
            let kind = input.first().and_then(|shape| shape["$schema"].as_str());
            match (step.call.as_str(), kind) {
                ("json", Some("{name}")) => {
                    ended(self.0.json(text(1), text(2), input.get(3)).await.map(named))
                }
                ("json", Some("Null")) => {
                    let sent = self.0.json(text(1), text(2), input.get(3)).await;
                    ended::<(), _>(sent)
                }
                ("cached", _) => ended(self.0.cached(text(1)).await.map(named)),
                ("text", _) => ended(self.0.text(text(0)).await),
                ("bytes", _) => {
                    let most = read(&input[1]);
                    let kept = |bytes: Vec<u8>| json!({ "$bytes": STANDARD.encode(bytes) });
                    ended(self.0.bytes(text(0), most).await.map(kept))
                }
                ("headers", _) => {
                    let said = self.0.headers(text(0)).await;
                    let fields = |headers: althar_connectors::http::Headers| {
                        let said = headers
                            .iter()
                            .map(|(name, value)| (name.to_owned(), json!(value)));
                        Value::Object(said.collect())
                    };
                    ended(said.map(fields))
                }
                ("allowance", _) => ok(self.0.allowance()),
                ("graphql", Some("Unknown")) => {
                    let variables = input.get(3).cloned().unwrap_or_else(|| json!({}));
                    ended(self.0.graphql::<Value>(text(1), text(2), variables).await)
                }
                ("graphql", Some("{viewer}")) => {
                    let variables = input.get(3).cloned().unwrap_or_else(|| json!({}));
                    let said = self.0.graphql(text(1), text(2), variables).await;
                    ended(said.map(|Viewer(viewer)| json!({ "viewer": named(viewer) })))
                }
                _ => None,
            }
        })
    }
}
