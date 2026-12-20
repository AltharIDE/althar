//! A module's docs.
use std::{collections::HashMap, fmt};

/// A thread's item.
#[derive(Clone, Debug, PartialEq)]
pub struct Item<'a, T: fmt::Display + ?Sized> {
    pub id: &'a str,
    kind: Kind,
    value: Box<T>,
}

#[derive(Copy, Clone)]
pub enum Kind {
    Reply,
    Tool { name: &'static str },
}

impl<'a, T: fmt::Display> fmt::Display for Item<'a, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.id, self.value)
    }
}

pub async fn read(limit: usize) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut seen: HashMap<String, u32> = HashMap::new();
    let raw = r#"a "raw" string"#;
    let byte = b'x';
    for (i, c) in "café 😀".chars().enumerate() {
        if i >= limit { break; }
        *seen.entry(c.to_string()).or_insert(0) += 1_000u32;
    }
    match seen.len() {
        0 => Err("nothing".into()),
        n @ 1..=9 => Ok(vec![n as u8, byte, 0xff, 0b1010]),
        _ => unreachable!("too many: {raw}"),
    }
}

macro_rules! twice {
    ($e:expr) => { $e * 2 };
}

const MAX: f64 = 1.5e-3;
static mut COUNT: i32 = -1;
