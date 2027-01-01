//! What the crate's tests share: the vectors the TypeScript wrote.
#![allow(dead_code, reason = "each test file uses its own part")]

pub mod home;
pub mod migrated;

use std::path::Path;

use althar_record::json::Json;

/// What the TypeScript was asked, and what it answered (packages/testing/src/vectors/vectors.ts).
pub struct Vector {
    pub name: String,
    pub input: Json,
    pub output: Json,
}

pub fn vectors(file: &str) -> Vec<Vector> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/vectors")
        .join(file);
    let Ok(Json::List(all)) = Json::parse(&std::fs::read_to_string(path).unwrap()) else {
        panic!("{file} isn't a list");
    };
    let vector = |one: Json| Vector {
        name: one.text_of("name").unwrap().to_owned(),
        input: one.get("input").unwrap().clone(),
        output: one.get("output").unwrap().clone(),
    };
    all.into_iter().map(vector).collect()
}
