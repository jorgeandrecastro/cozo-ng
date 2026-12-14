/*
 *  Copyright 2022, The Cozo Project Authors.
 *
 *  This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0.
 *  If a copy of the MPL was not distributed with this file,
 *  You can obtain one at https://mozilla.org/MPL/2.0/.
 *
 */

use uuid::Uuid;

use crate::data::json::JsonValue;
use crate::data::memcmp::{decode_bytes, MemCmpEncoder};
use crate::data::value::{DataValue, JsonData, Num, UuidWrapper, Validity, Vector};

#[test]
fn encode_decode_num() {
    use rand::prelude::*;

    let n = i64::MAX;
    let mut collected = vec![];

    let mut test_num = |n: Num| {
        let mut encoder = vec![];
        encoder.encode_num(n);
        let (decoded, rest) = Num::decode_from_key(&encoder);
        assert_eq!(decoded, n);
        assert!(rest.is_empty());
        collected.push(encoder);
    };
    for i in 0..54 {
        for j in 0..1000 {
            let vb = (n >> i) - j;
            for v in [vb, -vb - 1] {
                test_num(Num::Int(v));
            }
        }
    }
    test_num(Num::Float(f64::INFINITY));
    test_num(Num::Float(f64::NEG_INFINITY));
    test_num(Num::Float(f64::NAN));
    for _ in 0..100000 {
        let f = (rand::random::<f64>() - 0.5) * 2.0;
        test_num(Num::Float(f));
        test_num(Num::Float(1. / f));
    }
    let mut collected_copy = collected.clone();
    collected.sort();
    collected_copy.sort_by_key(|c| Num::decode_from_key(c).0);
    assert_eq!(collected, collected_copy);
}

#[test]
fn test_encode_decode_uuid() {
    let uuid = DataValue::Uuid(UuidWrapper(
        Uuid::parse_str("dd85b19a-5fde-11ed-a88e-1774a7698039").unwrap(),
    ));
    let mut encoder = vec![];
    encoder.encode_datavalue(&uuid);
    let (decoded, remaining) = DataValue::decode_from_key(&encoder);
    assert_eq!(decoded, uuid);
    assert!(remaining.is_empty());
}

#[test]
fn encode_decode_bytes() {
    let target = b"Lorem ipsum dolor sit amet, consectetur adipiscing elit...";
    for i in 0..target.len() {
        let bs = &target[i..];
        let mut encoder: Vec<u8> = vec![];
        encoder.encode_bytes(bs);
        let (decoded, remaining) = decode_bytes(&encoder);
        assert!(remaining.is_empty());
        assert_eq!(bs, decoded);

        let mut encoder: Vec<u8> = vec![];
        encoder.encode_bytes(target);
        encoder.encode_bytes(bs);
        encoder.encode_bytes(bs);
        encoder.encode_bytes(target);

        let (decoded, remaining) = decode_bytes(&encoder);
        assert_eq!(&target[..], decoded);

        let (decoded, remaining) = decode_bytes(remaining);
        assert_eq!(bs, decoded);

        let (decoded, remaining) = decode_bytes(remaining);
        assert_eq!(bs, decoded);

        let (decoded, remaining) = decode_bytes(remaining);
        assert_eq!(&target[..], decoded);
        assert!(remaining.is_empty());
    }
}

#[test]
fn specific_encode() {
    let mut encoder = vec![];
    encoder.encode_datavalue(&DataValue::from(2095));
    // println!("e1 {:?}", encoder);
    encoder.encode_datavalue(&DataValue::from("MSS"));
    // println!("e2 {:?}", encoder);
    let (a, remaining) = DataValue::decode_from_key(&encoder);
    // println!("r  {:?}", remaining);
    let (b, remaining) = DataValue::decode_from_key(remaining);
    assert!(remaining.is_empty());
    assert_eq!(a, DataValue::from(2095));
    assert_eq!(b, DataValue::from("MSS"));
}

#[test]
fn encode_decode_datavalues() {
    let mut dv = vec![
        DataValue::Null,
        DataValue::from(false),
        DataValue::from(true),
        DataValue::from(1),
        DataValue::from(1.0),
        DataValue::from(i64::MAX),
        DataValue::from(i64::MAX - 1),
        DataValue::from(i64::MAX - 2),
        DataValue::from(i64::MIN),
        DataValue::from(i64::MIN + 1),
        DataValue::from(i64::MIN + 2),
        DataValue::from(f64::INFINITY),
        DataValue::from(f64::NEG_INFINITY),
        DataValue::List(vec![]),
    ];
    dv.push(DataValue::List(dv.clone()));
    dv.push(DataValue::List(dv.clone()));
    let mut encoded = vec![];
    let v = DataValue::List(dv);
    encoded.encode_datavalue(&v);
    let (decoded, remaining) = DataValue::decode_from_key(&encoded);
    assert!(remaining.is_empty());
    assert_eq!(decoded, v);
}

/// Deterministic pseudo-random round-trip over all `DataValue` variants:
/// decode(encode(v)) must re-encode to identical bytes (the invariant key
/// ordering depends on), including for NaN payloads.
#[test]
fn fuzz_lite_random_datavalues_roundtrip() {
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

    fn random_value(rng: &mut Lcg, depth: usize) -> DataValue {
        match rng.below(if depth == 0 { 9 } else { 10 }) {
            0 => DataValue::Null,
            1 => DataValue::from(rng.below(2) == 1),
            2 => DataValue::from(rng.next() as i64),
            3 => DataValue::Num(Num::Float(f64::from_bits(
                rng.next() << 32 | rng.next(),
            ))),
            4 => {
                let chars = ['a', 'Z', '0', '\0', 'é', '🚀', '￿', '\n'];
                let s: String = (0..rng.below(20))
                    .map(|_| chars[rng.below(chars.len() as u64) as usize])
                    .collect();
                DataValue::from(s.as_str())
            }
            5 => DataValue::Bytes(
                (0..rng.below(32)).map(|_| rng.below(256) as u8).collect(),
            ),
            6 => {
                let bytes: [u8; 16] = std::array::from_fn(|_| rng.below(256) as u8);
                DataValue::Uuid(UuidWrapper(Uuid::from_bytes(bytes)))
            }
            7 => DataValue::Validity(Validity::from((
                rng.next() as i64,
                rng.below(2) == 1,
            ))),
            8 => {
                if rng.below(2) == 0 {
                    DataValue::Vec(Vector::F64(ndarray::Array1::from_vec(
                        (0..rng.below(8))
                            .map(|_| f64::from_bits(rng.next() << 32 | rng.next()))
                            .collect(),
                    )))
                } else {
                    DataValue::Vec(Vector::F32(ndarray::Array1::from_vec(
                        (0..rng.below(8))
                            .map(|_| f32::from_bits((rng.next() & 0xFFFF_FFFF) as u32))
                            .collect(),
                    )))
                }
            }
            9 => {
                let j: JsonValue = serde_json::json!({
                    "i": rng.next() as i64,
                    "s": "x".repeat(rng.below(5) as usize),
                    "a": [rng.below(2) == 1, null, 1.5],
                });
                DataValue::Json(JsonData(j))
            }
            _ => DataValue::List(
                (0..rng.below(5))
                    .map(|_| random_value(rng, depth - 1))
                    .collect(),
            ),
        }
    }

    let mut rng = Lcg(0xC0FFEE);
    for _ in 0..20_000 {
        let v = random_value(&mut rng, 3);
        let mut encoded = vec![];
        encoded.encode_datavalue(&v);
        let (decoded, remaining) = DataValue::decode_from_key(&encoded);
        assert!(remaining.is_empty(), "trailing bytes for {v:?}");
        let mut reencoded = vec![];
        reencoded.encode_datavalue(&decoded);
        assert_eq!(encoded, reencoded, "round-trip mismatch for {v:?}");
    }
}
