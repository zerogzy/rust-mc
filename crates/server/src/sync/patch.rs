//! 只说变了的：两份 JSON 的差（openspec 变更 net-compact D1）。正在干活的机器每刻只有一两个数在变，不用整份发。
//!
//! 收的那边手里有旧的一份。每个节点是下面三种之一；数组的长度变了、种类变了、写差还不如整个写短的，都整个换。

use protocol::game::types::DATA;
use protocol::{ByteReader, CodecError, FriendlyByteBuf, StreamCodec};
use serde_json::{Map, Value};

const SET: u8 = 0;
const MERGE: u8 = 1;
const REMOVE: u8 = 2;

/// 最多套几层，和 `serde_json` 读的时候一样。
const MAX_DEPTH: usize = 128;

fn set(v: &Value) -> Result<Vec<u8>, CodecError> {
    let mut o = FriendlyByteBuf::new();
    o.write_byte(SET);
    DATA.encode(&mut o, &serde_json::to_vec(v).map_err(|e| CodecError(e.to_string()))?.into())?;
    Ok(o.into_vec())
}

/// 从 `old` 到 `new` 的差；一样就是 None。
pub fn diff(old: &Value, new: &Value) -> Result<Option<Vec<u8>>, CodecError> {
    if old == new {
        return Ok(None);
    }
    let mut o = FriendlyByteBuf::new();
    o.write_byte(MERGE);
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            let mut parts = Vec::new();
            for (k, v) in b {
                let part = match a.get(k) {
                    Some(old) => diff(old, v)?,
                    None => Some(set(v)?),
                };
                parts.extend(part.map(|p| (k, p)));
            }
            parts.extend(a.keys().filter(|k| !b.contains_key(*k)).map(|k| (k, vec![REMOVE])));
            o.write_count(parts.len())?;
            for (k, p) in parts {
                o.write_utf(k)?;
                o.write_bytes(&p);
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            let mut parts = Vec::new();
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                parts.extend(diff(a, b)?.map(|p| (i, p)));
            }
            o.write_count(parts.len())?;
            for (i, p) in parts {
                o.write_var_int(i as i32);
                o.write_bytes(&p);
            }
        }
        _ => return set(new).map(Some),
    }
    let (merged, whole) = (o.into_vec(), set(new)?);
    Ok(Some(if merged.len() < whole.len() { merged } else { whole }))
}

/// 把 `diff` 写的放进 `v`。`v` 不是当时的那一份、放不进去就是错误。
pub fn apply(v: &mut Value, i: &mut ByteReader) -> Result<(), CodecError> {
    match node(v, i, 0)? {
        true => Ok(()),
        false => Err(CodecError::new("差的最外层是去掉")),
    }
}

/// 返回假 = 这一个去掉。
fn node(v: &mut Value, i: &mut ByteReader, depth: usize) -> Result<bool, CodecError> {
    if depth > MAX_DEPTH {
        return Err(CodecError::new("差套得太深"));
    }
    match i.read_byte()? {
        SET => *v = serde_json::from_slice(&DATA.decode(i)?).map_err(|e| CodecError(format!("差里的值：{e}")))?,
        MERGE => match v {
            Value::Object(m) => {
                for _ in 0..i.read_count()? {
                    let k = i.read_utf()?;
                    merge(m, k, i, depth)?;
                }
            }
            Value::Array(a) => {
                for _ in 0..i.read_count()? {
                    let n = i.read_var_int()?;
                    let len = a.len();
                    let at = usize::try_from(n).ok().and_then(|n| a.get_mut(n)).ok_or_else(|| CodecError(format!("差里说第 {n} 个，一共 {len} 个")))?;
                    if !node(at, i, depth + 1)? {
                        return Err(CodecError::new("数组里的不能去掉"));
                    }
                }
            }
            _ => return Err(CodecError::new("差对不上手里的那一份")),
        },
        REMOVE => return Ok(false),
        n => return Err(CodecError(format!("差没有第 {n} 种"))),
    }
    Ok(true)
}

fn merge(m: &mut Map<String, Value>, k: String, i: &mut ByteReader, depth: usize) -> Result<(), CodecError> {
    if !node(m.entry(k.as_str()).or_insert(Value::Null), i, depth + 1)? {
        m.remove(&k);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn there(old: &Value, new: &Value) -> usize {
        let Some(bytes) = diff(old, new).unwrap() else {
            assert_eq!(old, new);
            return 0;
        };
        let (mut got, mut i) = (old.clone(), ByteReader::new(&bytes));
        apply(&mut got, &mut i).unwrap();
        assert_eq!((&got, i.remaining()), (new, 0), "{old} -> {new}");
        for n in 0..bytes.len() {
            assert!(apply(&mut old.clone(), &mut ByteReader::new(&bytes[..n])).is_err(), "截到 {n} 字节");
        }
        bytes.len()
    }

    #[test]
    fn 来回一样() {
        let all = [
            json!(null),
            json!(3),
            json!("字"),
            json!([]),
            json!([1, 2, 3]),
            json!([1, 5, 3]),
            json!([1, 2]),
            json!({}),
            json!({ "a": 1, "b": [1, { "c": 0.1 }], "d": { "e": "x", "f": null } }),
            json!({ "a": 1, "b": [1, { "c": 0.2 }], "d": { "e": "x" } }),
            json!({ "a": { "z": 1 }, "b": null, "g": [1] }),
            json!({ "0": 7 }),
        ];
        for a in &all {
            for b in &all {
                there(a, b);
            }
        }
    }

    #[test]
    fn 只变一个数时很短() {
        let machine = |energy: i64| json!({ "block": "ultimate_energy_cube", "tech": { "energy": 0, "mek": { "energy": energy, "cfg": [null, [1, 2, 3], null], "n": [1, 2, 3, 4] } } });
        assert!(there(&machine(123_456), &machine(123_616)) < 40);
    }

    #[test]
    fn 对不上手里的报错() {
        let bytes = diff(&json!({ "a": [1, 2, 3, 4, 5, 6, 7, 8] }), &json!({ "a": [1, 2, 3, 4, 5, 6, 7, 9] })).unwrap().unwrap();
        for mut other in [json!(1), json!({ "a": 1 }), json!({ "a": [1] }), json!({})] {
            assert!(apply(&mut other, &mut ByteReader::new(&bytes)).is_err(), "{other}");
        }
    }
}
