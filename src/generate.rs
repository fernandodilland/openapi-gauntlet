//! Generates values that match a schema.
use crate::{
    rng::Rng,
    schema::{Direction, Schema, resolve},
};
use regex_syntax::hir::{Class, Hir, HirKind};
use serde_json::{Map, Number, Value, json};

/// How deep a value may be nested before only the required parts are generated.
const DEEP: usize = 4;
const TOO_DEEP: usize = 24;

const PLAIN: &[char] = &['a', 'b', 'e', 'n', 's', 'z', 'A', 'Z', '0', '7'];
const SPECIAL: &[char] = &[' ', '\'', '"', '%', '&', '/', '<', '\\', 'ñ', '中', '🦀'];

/// Generates a valid value. Fails if the schema cannot be satisfied or combines
/// restrictions in a way that is hard to meet by chance.
pub(crate) fn generate(document: &Value, schema: &Schema, rng: &mut Rng) -> Option<Value> {
    (0..100).find_map(|_| {
        Generator { document, rng }
            .value(&schema.value, 0)
            .filter(|value| schema.is_valid(value))
    })
}

struct Generator<'a> {
    document: &'a Value,
    rng: &'a mut Rng,
}

impl Generator<'_> {
    fn value(&mut self, schema: &Value, depth: usize) -> Option<Value> {
        if depth > TOO_DEEP {
            return None;
        }
        let schema = match self.flatten(schema, depth)? {
            Value::Object(schema) => schema,
            Value::Bool(false) => return None,
            _ => Map::new(),
        };
        if let Some(value) = schema.get("const") {
            return Some(value.clone());
        }
        if let Some(Value::Array(options)) = schema.get("enum") {
            return self.rng.pick(options).cloned();
        }
        let kind = match schema.get("type") {
            Some(Value::String(kind)) => kind.as_str(),
            Some(Value::Array(kinds)) => self.rng.pick(kinds)?.as_str()?,
            _ => infer_type(&schema),
        };
        match kind {
            "null" => Some(Value::Null),
            "boolean" => Some(Value::Bool(self.rng.one_in(2))),
            "integer" => self.integer(&schema),
            "number" => self.number(&schema),
            "string" => self.string(&schema).map(Value::String),
            "array" => self.array(&schema, depth),
            "object" => self.object(&schema, depth),
            _ => None,
        }
    }

    /// Resolves references and combinations into a single schema.
    fn flatten(&mut self, schema: &Value, depth: usize) -> Option<Value> {
        let schema = resolve_once(self.document, schema)?;
        let Value::Object(object) = schema else {
            return Some(schema);
        };
        if depth > TOO_DEEP {
            return None;
        }
        let mut parts = match object.get("allOf") {
            Some(Value::Array(parts)) => parts.clone(),
            _ => Vec::new(),
        };
        for keyword in ["anyOf", "oneOf"] {
            if let Some(Value::Array(options)) = object.get(keyword) {
                parts.push(self.rng.pick(options)?.clone());
            }
        }
        let mut merged = object;
        merged.retain(|keyword, _| !matches!(keyword.as_str(), "allOf" | "anyOf" | "oneOf"));
        for part in parts {
            match self.flatten(&part, depth + 1)? {
                Value::Object(part) => merge(&mut merged, part),
                Value::Bool(false) => return None,
                _ => {}
            }
        }
        Some(Value::Object(merged))
    }

    fn integer(&mut self, schema: &Map<String, Value>) -> Option<Value> {
        let (least, greatest) = match schema.get("format").and_then(Value::as_str) {
            Some("int32") => (i64::from(i32::MIN), i64::from(i32::MAX)),
            Some("int64") => (i64::MIN, i64::MAX),
            _ => (-1000, 1000),
        };
        let limit = |keyword| schema.get(keyword).and_then(whole);
        let low = limit("minimum").max(limit("exclusiveMinimum").map(|n| n.saturating_add(1)));
        let high = limit("maximum").into_iter();
        let high = high
            .chain(limit("exclusiveMaximum").map(|n| n.saturating_sub(1)))
            .min();
        let (low, high) = match (low, high) {
            (Some(low), Some(high)) => (low, high),
            (Some(low), None) => (low, greatest.max(low.saturating_add(1000))),
            (None, Some(high)) => (least.min(high.saturating_sub(1000)), high),
            (None, None) => (least, greatest),
        };
        if low > high {
            return None;
        }
        let near = (low.max(-100).min(high), high.min(100).max(low));
        let number = match self.rng.below(6) {
            0 => low,
            1 => high,
            // Small numbers are more likely to exist.
            2..=4 => self.rng.range(near.0, near.1),
            _ => self.rng.range(low, high),
        };
        let number = match limit("multipleOf") {
            Some(factor) if factor > 0 => {
                let below = number
                    - number
                        .rem_euclid(factor)
                        .min(number.saturating_sub(i64::MIN));
                if below < low {
                    below.checked_add(factor)?
                } else {
                    below
                }
            }
            _ => number,
        };
        Some(number.into())
    }

    #[allow(clippy::cast_precision_loss)]
    fn number(&mut self, schema: &Map<String, Value>) -> Option<Value> {
        let limit = |keyword| schema.get(keyword).and_then(Value::as_f64);
        let low = limit("minimum").or(limit("exclusiveMinimum"));
        let high = limit("maximum").or(limit("exclusiveMaximum"));
        let low = low.unwrap_or_else(|| high.map_or(-1000.0, |high| high - 1000.0));
        let high = high.unwrap_or(low + 2000.0);
        let fraction = self.rng.range(0, 10_000) as f64 / 10_000.0;
        let mut number = match self.rng.below(6) {
            0 => low,
            1 => high,
            _ => ((low + (high - low) * fraction) * 100.0).round() / 100.0,
        };
        if let Some(factor) = limit("multipleOf").filter(|factor| *factor > 0.0) {
            number = (number / factor).ceil() * factor;
        }
        Number::from_f64(number).map(Value::Number)
    }

    fn string(&mut self, schema: &Map<String, Value>) -> Option<String> {
        if let Some(pattern) = schema.get("pattern").and_then(Value::as_str) {
            return self.matching(pattern);
        }
        if let Some(format) = schema.get("format").and_then(Value::as_str)
            && let Some(text) = self.formatted(format)
        {
            return Some(text);
        }
        let limit = |keyword| schema.get(keyword).and_then(whole).unwrap_or(-1);
        let low = limit("minLength").max(0);
        let high = match limit("maxLength") {
            -1 => low.saturating_add(12),
            high => high,
        };
        let length = match self.rng.below(5) {
            0 => low,
            // Unless the limit is only there for the sake of having one.
            1 if high <= 10_000 => high,
            _ => self.rng.range(low, high.min(low.saturating_add(12))),
        };
        // Mostly plain text, and now and then something that needs more care.
        let set = if self.rng.one_in(4) { SPECIAL } else { PLAIN };
        (0..length).map(|_| self.rng.pick(set)).collect()
    }

    fn formatted(&mut self, format: &str) -> Option<String> {
        let mut number = |low, high| self.rng.range(low, high);
        let mut date = || {
            format!(
                "{}-{:02}-{:02}",
                number(1970, 2037),
                number(1, 12),
                number(1, 28)
            )
        };
        Some(match format {
            "date" => date(),
            "date-time" => {
                let date = date();
                format!(
                    "{date}T{:02}:{:02}:{:02}Z",
                    number(0, 23),
                    number(0, 59),
                    number(0, 59)
                )
            }
            "time" => format!(
                "{:02}:{:02}:{:02}Z",
                number(0, 23),
                number(0, 59),
                number(0, 59)
            ),
            "duration" => format!("P{}DT{}H", number(0, 30), number(1, 23)),
            "email" | "idn-email" => format!("user{}@example.com", number(0, 999)),
            "hostname" | "idn-hostname" => format!("host{}.example.com", number(0, 999)),
            "ipv4" => format!("192.0.2.{}", number(0, 255)),
            "ipv6" => format!("2001:db8::{:x}", number(1, 0xffff)),
            "uri" | "url" | "iri" => format!("https://example.com/{}", number(0, 999)),
            "uri-reference" | "iri-reference" => format!("/{}", number(0, 999)),
            "byte" => ["", "YQ==", "aGVsbG8="][self.rng.below(3)].to_owned(),
            "uuid" => {
                let (a, b) = (self.rng.next(), self.rng.next());
                format!(
                    "{:08x}-{:04x}-4{:03x}-a{:03x}-{:012x}",
                    a >> 32,
                    a >> 16 & 0xffff,
                    a & 0xfff,
                    b >> 48 & 0xfff,
                    b & 0xffff_ffff_ffff
                )
            }
            _ => return None,
        })
    }

    /// A string that matches a regular expression. Fails for look-around and
    /// other features that have no direct counterpart in a generator.
    fn matching(&mut self, pattern: &str) -> Option<String> {
        // In JSON Schema, `\d` only stands for ASCII digits.
        let ascii = pattern
            .replace("\\d", "[0-9]")
            .replace("\\w", "[0-9A-Za-z_]");
        let hir = regex_syntax::parse(&ascii).ok()?;
        let mut bytes = Vec::new();
        self.expression(&hir, &mut bytes)?;
        String::from_utf8(bytes).ok()
    }

    fn expression(&mut self, hir: &Hir, out: &mut Vec<u8>) -> Option<()> {
        match hir.kind() {
            HirKind::Empty | HirKind::Look(_) => {}
            HirKind::Literal(literal) => out.extend(&literal.0),
            HirKind::Class(Class::Unicode(class)) => {
                let range = self.rng.pick(class.ranges())?;
                // Prefers readable characters if there are any.
                let printable = |c: char| u32::from(c).clamp(0x21, 0x7e);
                let (start, end) = (u32::from(range.start()), u32::from(range.end()));
                let (low, high) = (printable(range.start()), printable(range.end()));
                let readable = start <= high && low <= end && low <= high;
                let (low, high) = if readable && low >= start && high <= end {
                    (low, high)
                } else {
                    (start, end.min(start.saturating_add(50)))
                };
                let code = u32::try_from(self.rng.range(low.into(), high.into())).ok()?;
                out.extend(char::from_u32(code)?.to_string().into_bytes());
            }
            HirKind::Class(Class::Bytes(class)) => {
                out.push(self.rng.pick(class.ranges())?.start());
            }
            HirKind::Repetition(repetition) => {
                let low = i64::from(repetition.min);
                let high = repetition.max.map_or(low + 6, i64::from).min(low + 6);
                for _ in 0..self.rng.range(low, high) {
                    self.expression(&repetition.sub, out)?;
                }
            }
            HirKind::Capture(capture) => self.expression(&capture.sub, out)?,
            HirKind::Concat(parts) => {
                for part in parts {
                    self.expression(part, out)?;
                }
            }
            HirKind::Alternation(options) => {
                let option = self.rng.pick(options)?;
                self.expression(option, out)?;
            }
        }
        Some(())
    }

    fn array(&mut self, schema: &Map<String, Value>, depth: usize) -> Option<Value> {
        let limit = |keyword| schema.get(keyword).and_then(whole);
        let low = limit("minItems").unwrap_or(0).max(0);
        let extra = if depth > DEEP { 0 } else { 3 };
        let high = limit("maxItems").unwrap_or(i64::MAX).min(low + extra);
        let length = usize::try_from(self.rng.range(low, high.max(low))).ok()?;
        let first = schema.get("prefixItems").and_then(Value::as_array);
        let rest = schema.get("items").unwrap_or(&Value::Bool(true));
        let unique = schema.get("uniqueItems") == Some(&Value::Bool(true));
        let mut items = Vec::new();
        for i in 0..length {
            let schema = first.and_then(|first| first.get(i)).unwrap_or(rest);
            let mut item = self.value(schema, depth + 1)?;
            for _ in 0..20 {
                if !unique || !items.contains(&item) {
                    break;
                }
                item = self.value(schema, depth + 1)?;
            }
            items.push(item);
        }
        Some(Value::Array(items))
    }

    fn object(&mut self, schema: &Map<String, Value>, depth: usize) -> Option<Value> {
        let empty = Map::new();
        let properties = schema
            .get("properties")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let required = schema.get("required").and_then(Value::as_array);
        let required: Vec<_> = required
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let any = Value::Bool(true);
        let others = schema.get("additionalProperties").unwrap_or(&any);

        let mut object = Map::new();
        for (name, property) in properties {
            if required.contains(&name.as_str()) {
                object.insert(name.clone(), self.value(property, depth + 1)?);
            } else if depth <= DEEP && !self.is_read_only(property) && self.rng.one_in(2) {
                // An optional property that is hard to generate can be left out.
                if let Some(value) = self.value(property, depth + 1) {
                    object.insert(name.clone(), value);
                }
            }
        }
        for name in required {
            if !object.contains_key(name) {
                object.insert(name.to_owned(), self.value(others, depth + 1)?);
            }
        }
        // A map with free keys.
        let few = schema.get("minProperties").and_then(whole).unwrap_or(0);
        let few = usize::try_from(few).unwrap_or(0);
        if others.is_object() || object.len() < few {
            let count = if depth > DEEP {
                few
            } else {
                few.max(self.rng.below(3))
            };
            for i in 0..count {
                if object.len() < count {
                    object.insert(format!("key{i}"), self.value(others, depth + 1)?);
                }
            }
        }
        Some(Value::Object(object))
    }

    fn is_read_only(&self, property: &Value) -> bool {
        let marked = |p: &Value| p.get(Direction::Request.excluded()) == Some(&Value::Bool(true));
        marked(property) || resolve(self.document, property).is_ok_and(marked)
    }
}

/// Follows a reference and keeps what is written next to it.
fn resolve_once(document: &Value, schema: &Value) -> Option<Value> {
    let mut schema = schema.clone();
    for _ in 0..32 {
        let Value::Object(object) = &mut schema else {
            return Some(schema);
        };
        let Some(reference) = object.remove("$ref") else {
            return Some(schema);
        };
        let target = document.pointer(reference.as_str()?.strip_prefix('#')?)?;
        let mut target = target.clone();
        if let Value::Object(target) = &mut target {
            merge(target, std::mem::take(object));
        }
        schema = target;
    }
    None
}

/// Adds the restrictions of `other`. Those that cannot be combined replace the
/// previous ones; the result is validated anyway.
fn merge(schema: &mut Map<String, Value>, other: Map<String, Value>) {
    for (keyword, value) in other {
        match (schema.get_mut(&keyword), value) {
            (Some(Value::Object(old)), Value::Object(new)) if keyword == "properties" => {
                old.extend(new);
            }
            (Some(Value::Array(old)), Value::Array(new)) if keyword == "required" => {
                old.extend(new);
            }
            (_, value) => {
                schema.insert(keyword, value);
            }
        }
    }
}

fn infer_type(schema: &Map<String, Value>) -> &'static str {
    let has = |keywords: &[&str]| keywords.iter().any(|k| schema.contains_key(*k));
    if has(&[
        "properties",
        "required",
        "additionalProperties",
        "minProperties",
    ]) {
        "object"
    } else if has(&["items", "prefixItems", "minItems", "maxItems"]) {
        "array"
    } else if has(&[
        "minimum",
        "maximum",
        "multipleOf",
        "exclusiveMinimum",
        "exclusiveMaximum",
    ]) {
        "number"
    } else {
        "string"
    }
}

/// Reads a whole number, also if it is written as `5.0`.
#[allow(clippy::cast_possible_truncation)]
fn whole(value: &Value) -> Option<i64> {
    let float = || {
        value
            .as_f64()
            .filter(|f| f.fract() == 0.0 && f.abs() < 9e15)
            .map(|f| f as i64)
    };
    value.as_i64().or_else(float)
}

/// Values of every type, to replace others with.
pub(crate) fn unrelated(rng: &mut Rng) -> Value {
    let options = [
        json!(null),
        json!(true),
        json!("x"),
        json!(-1),
        json!(0.5),
        json!([]),
        json!({}),
    ];
    rng.pick(&options).cloned().unwrap_or_default()
}
