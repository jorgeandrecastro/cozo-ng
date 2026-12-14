//! Fuzz-lite regression tests: mutated scripts must never panic the engine,
//! whatever they contain. (A full fuzz setup with cargo-fuzz/libFuzzer can
//! build on the same seeds later.)

use std::collections::BTreeMap;

use cozo::{DbInstance, ScriptMutability};

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 11
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const SEEDS: &[&str] = &[
    ":create t {id: Int => v: String, w: Float default 1.5}",
    "?[id, v] <- [[1, 'a'], [2, 'b']] :put t {id => v}",
    "?[x] := *t{id: x, v}, x > $p",
    "?[a, b] := a in [1, 2, 3], b = a * 2 + 1",
    "::relations",
    "?[n] := n = count { *t{id} }",
    "{ ?[x] <- [[1]] :put t {id => x, v => 'z'} } %return x",
];

#[test]
fn parser_never_panics_on_mutated_scripts() {
    let db = DbInstance::default();
    db.run_script(
        ":create t {id: Int => v: String, w: Float default 1.5}",
        BTreeMap::new(),
        ScriptMutability::Mutable,
    )
    .unwrap();

    let mut rng = Lcg(0x5EED);
    for i in 0..400 {
        let seed = SEEDS[(i % SEEDS.len()) as u64 as usize];
        let mut bytes = seed.as_bytes().to_vec();
        let mutations = 1 + rng.below(6);
        for _ in 0..mutations {
            if bytes.is_empty() {
                break;
            }
            let pos = rng.below(bytes.len() as u64) as usize;
            match rng.below(3) {
                0 => bytes[pos] = rng.below(256) as u8,
                1 => {
                    bytes.insert(pos, rng.below(256) as u8);
                }
                _ => {
                    bytes.remove(pos);
                }
            }
        }
        let script = String::from_utf8_lossy(&bytes).into_owned();
        // Any result is acceptable (Ok or Err); a panic fails the test.
        let _ = db.run_script(&script, BTreeMap::new(), ScriptMutability::Mutable);
        let _ = db.run_script(&script, BTreeMap::new(), ScriptMutability::Immutable);
    }
}
