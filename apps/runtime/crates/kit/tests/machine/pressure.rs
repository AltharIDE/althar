//! How many agents may work as the computer is short of memory or cores and well again, held to what the TypeScript lets
//! work and says why (tests/vectors/pressure.json, written by packages/runtime/tests/kit/machine/pressureVectors.test.ts).

use althar_kit::machine::pressure::{
    Admission, Cores, Memory, MemoryLevel, PressureReading, Short,
};
use serde_json::Value;

const VECTORS: &str = include_str!("../vectors/pressure.json");

fn number(of: &Value) -> f64 {
    of.as_f64().unwrap()
}

fn reading(said: &Value) -> PressureReading {
    let (cores, memory) = (&said["cores"], &said["memory"]);
    PressureReading {
        at: said["at"].as_i64().unwrap(),
        cores: Cores {
            busy: number(&cores["busy"]),
            total: number(&cores["total"]),
            count: number(&cores["count"]) as u32,
        },
        memory: (!memory.is_null()).then(|| Memory {
            used: number(&memory["used"]),
            total: number(&memory["total"]),
        }),
        level: said["pressure"].as_str().map(|level| match level {
            "normal" => MemoryLevel::Normal,
            "warning" => MemoryLevel::Warning,
            _ => MemoryLevel::Critical,
        }),
        contention: said["contention"].as_f64(),
    }
}

#[test]
fn as_many_may_work_as_the_typescript_lets_and_for_the_same_reason() {
    let cases: Vec<Value> = serde_json::from_str(VECTORS).unwrap();
    assert!(!cases.is_empty());
    for case in &cases {
        let (name, input) = (&case["name"], &case["input"]);
        let configured = input["configured"].as_i64().unwrap();
        let readings = input["readings"].as_array().unwrap();
        let mut admission = Admission::default();
        for (n, (one, answer)) in (readings.iter())
            .zip(case["output"].as_array().unwrap())
            .enumerate()
        {
            let active = one["active"].as_u64().unwrap() as usize;
            let changed = admission.observe(reading(&one["reading"]), configured, active);
            let why = admission.why(configured).map(|why| match why {
                Short::Memory => "memory",
                Short::Cpu => "cpu",
            });
            assert_eq!(
                (changed, admission.capacity(configured), why),
                (
                    answer["changed"].as_bool().unwrap(),
                    answer["capacity"].as_i64().unwrap(),
                    answer["why"].as_str()
                ),
                "{name}, reading {n}"
            );
        }
    }
}
