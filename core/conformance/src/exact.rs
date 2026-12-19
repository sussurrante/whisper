//! The `exact` class: parsed JSON values equal. Object key order matters, strings compare
//! byte for byte, numbers compare as f64 (so `1e-5` equals `1.0e-5` and `11000` equals
//! `11000.0`). Needs serde_json's `preserve_order`, or key order would be lost on parsing.
use serde_json::Value;

/// `Ok` when equal, otherwise a message naming the first difference by its JSON path.
pub fn equal(expected: &Value, actual: &Value) -> Result<(), String> {
    walk(expected, actual, "$")
}

fn walk(e: &Value, a: &Value, path: &str) -> Result<(), String> {
    match (e, a) {
        (Value::Null, Value::Null) => Ok(()),
        (Value::Bool(x), Value::Bool(y)) if x == y => Ok(()),
        (Value::Number(x), Value::Number(y)) => {
            if x.as_f64() == y.as_f64() {
                Ok(())
            } else {
                Err(format!("{path}: expected {x}, got {y}"))
            }
        }
        (Value::String(x), Value::String(y)) => {
            if x.as_bytes() == y.as_bytes() {
                Ok(())
            } else {
                Err(format!("{path}: expected {x:?}, got {y:?}"))
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Err(format!(
                    "{path}: expected {} items, got {}",
                    x.len(),
                    y.len()
                ));
            }
            for (i, (xi, yi)) in x.iter().zip(y).enumerate() {
                walk(xi, yi, &format!("{path}[{i}]"))?;
            }
            Ok(())
        }
        (Value::Object(x), Value::Object(y)) => {
            let xk: Vec<&String> = x.keys().collect();
            let yk: Vec<&String> = y.keys().collect();
            if xk != yk {
                let same_set = xk.len() == yk.len() && xk.iter().all(|k| y.contains_key(*k));
                return Err(if same_set {
                    format!("{path}: key order differs: expected {xk:?}, got {yk:?}")
                } else {
                    format!("{path}: keys differ: expected {xk:?}, got {yk:?}")
                });
            }
            for (k, xv) in x {
                walk(xv, &y[k], &format!("{path}.{k}"))?;
            }
            Ok(())
        }
        _ => Err(format!("{path}: expected {e}, got {a}")),
    }
}
