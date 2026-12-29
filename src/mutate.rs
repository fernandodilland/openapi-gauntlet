//! Introduces mistakes into valid values.
use crate::{generate::unrelated, rng::Rng, schema::Schema};
use serde_json::{Value, json};

/// Changes one thing so that the value no longer matches the schema. Returns
/// what was done. Fails if nothing tried makes a difference, for example because
/// the schema allows everything.
pub(crate) fn invalidate(value: &Value, schema: &Schema, rng: &mut Rng) -> Option<(Value, String)> {
    (0..60).find_map(|_| {
        let mut changed = value.clone();
        let description = mutate(&mut changed, rng)?;
        (!schema.is_valid(&changed)).then_some((changed, description))
    })
}

fn mutate(value: &mut Value, rng: &mut Rng) -> Option<String> {
    let mut places = Vec::new();
    list(value, String::new(), &mut places);
    let place = rng.pick(&places)?.clone();
    let name = if place.is_empty() {
        "the body"
    } else {
        place.as_str()
    };
    let target = value.pointer_mut(&place)?;
    let other = match target {
        Value::Object(object) if rng.one_in(2) => {
            let keys: Vec<_> = object.keys().cloned().collect();
            if keys.is_empty() || rng.one_in(4) {
                object.insert("unexpected".to_owned(), json!(1));
                return Some(format!("{name} has an unexpected property"));
            }
            let key = rng.pick(&keys)?;
            object.remove(key);
            return Some(format!("{name} lacks the property {key:?}"));
        }
        Value::Array(items) if rng.one_in(2) => {
            let item = items.first().cloned().unwrap_or(Value::Null);
            items.resize(if rng.one_in(2) { 0 } else { 101 }, item);
            return Some(format!("{name} has {} elements", items.len()));
        }
        Value::String(_) if rng.one_in(2) => match rng.below(3) {
            0 => json!(""),
            1 => json!("x".repeat(300)),
            _ => json!("not valid"),
        },
        Value::Number(_) if rng.one_in(2) => match rng.below(3) {
            0 => json!(i64::MIN),
            1 => json!(u64::MAX),
            _ => json!(0.5),
        },
        _ => unrelated(rng),
    };
    let shown = if other.as_str().is_some_and(|text| text.len() > 20) {
        "a string of 300 characters".to_owned()
    } else {
        other.to_string()
    };
    *target = other;
    Some(format!("{name} is {shown}"))
}

/// The JSON pointers to a value and everything inside it.
fn list(value: &Value, place: String, places: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            for (key, value) in object {
                let key = key.replace('~', "~0").replace('/', "~1");
                list(value, format!("{place}/{key}"), places);
            }
        }
        Value::Array(items) => {
            for (i, value) in items.iter().enumerate() {
                list(value, format!("{place}/{i}"), places);
            }
        }
        _ => {}
    }
    places.push(place);
}
