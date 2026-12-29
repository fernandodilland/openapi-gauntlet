//! Turns the schemas of a document into plain JSON Schema.
use crate::Error;
use serde_json::{Map, Value, json};

/// Properties can be meant only for requests or only for responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    Request,
    Response,
}

impl Direction {
    /// The keyword of the properties that do not appear in this direction.
    pub(crate) fn excluded(self) -> &'static str {
        match self {
            Self::Request => "readOnly",
            Self::Response => "writeOnly",
        }
    }
}

/// Follows references until it finds something else.
pub(crate) fn resolve<'a>(document: &'a Value, mut value: &'a Value) -> Result<&'a Value, Error> {
    for _ in 0..32 {
        let Some(reference) = value.get("$ref").and_then(Value::as_str) else {
            return Ok(value);
        };
        let target = reference
            .strip_prefix('#')
            .and_then(|p| document.pointer(p));
        value = target.ok_or_else(|| Error::Reference(reference.to_owned()))?;
    }
    Err(Error::Reference(
        value["$ref"].as_str().unwrap_or_default().to_owned(),
    ))
}

/// The document with its reusable schemas as plain JSON Schema.
pub(crate) fn normalize_components(document: &Value, old: bool, direction: Direction) -> Value {
    let mut document = document.clone();
    let schemas = document
        .pointer("/components/schemas")
        .and_then(Value::as_object)
        .cloned();
    if let Some(schemas) = schemas {
        let schemas: Map<_, _> = schemas
            .into_iter()
            .map(|(name, schema)| (name, normalize(&document, schema, old, direction)))
            .collect();
        document["components"]["schemas"] = Value::Object(schemas);
    }
    document
}

/// Rewrites what `OpenAPI` does differently from JSON Schema. `old` stands for
/// version 3.0.
pub(crate) fn normalize(document: &Value, schema: Value, old: bool, direction: Direction) -> Value {
    let Value::Object(mut schema) = schema else {
        return schema;
    };
    if old && schema.contains_key("$ref") {
        schema.retain(|key, _| key == "$ref");
        return Value::Object(schema);
    }
    exclude_properties(document, &mut schema, direction);

    let next = |schema: Value| normalize(document, schema, old, direction);
    for (keyword, value) in &mut schema {
        let taken = match keyword.as_str() {
            "properties" | "patternProperties" | "$defs" | "dependentSchemas" => {
                let Value::Object(schemas) = value.take() else {
                    continue;
                };
                schemas
                    .into_iter()
                    .map(|(name, schema)| (name, next(schema)))
                    .collect()
            }
            "allOf" | "anyOf" | "oneOf" | "prefixItems" => {
                let Value::Array(schemas) = value.take() else {
                    continue;
                };
                schemas.into_iter().map(next).collect()
            }
            "items"
            | "additionalProperties"
            | "not"
            | "contains"
            | "if"
            | "then"
            | "else"
            | "propertyNames"
            | "unevaluatedProperties"
            | "unevaluatedItems" => next(value.take()),
            _ => continue,
        };
        *value = taken;
    }
    if !old {
        return Value::Object(schema);
    }

    for (exclusive, limit) in [
        ("exclusiveMinimum", "minimum"),
        ("exclusiveMaximum", "maximum"),
    ] {
        if let Some(Value::Bool(yes)) = schema.get(exclusive).cloned() {
            schema.remove(exclusive);
            if let Some(value) = schema.get(limit).cloned().filter(|_| yes) {
                schema.remove(limit);
                schema.insert(exclusive.to_owned(), value);
            }
        }
    }
    if schema.remove("nullable") == Some(Value::Bool(true)) {
        return json!({ "anyOf": [schema, { "type": "null" }] });
    }
    Value::Object(schema)
}

/// Removes the properties of the other direction from the required ones.
fn exclude_properties(document: &Value, schema: &mut Map<String, Value>, direction: Direction) {
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return;
    };
    let excluded = |name: &Value| {
        let property = name.as_str().and_then(|name| properties.get(name));
        let resolved = property.and_then(|p| resolve(document, p).ok());
        let marked = |p: &Value| p.get(direction.excluded()) == Some(&Value::Bool(true));
        property.is_some_and(marked) || resolved.is_some_and(marked)
    };
    let Some(Value::Array(required)) = schema.get("required") else {
        return;
    };
    let required = required
        .iter()
        .filter(|name| !excluded(name))
        .cloned()
        .collect();
    schema.insert("required".to_owned(), required);
}

/// A schema that is ready to generate and to validate values.
#[derive(Debug)]
pub(crate) struct Schema {
    pub(crate) value: Value,
    validator: jsonschema::Validator,
}

impl Schema {
    /// Prepares a schema that has already been normalized.
    pub(crate) fn new(document: &Value, value: Value) -> Result<Self, String> {
        let root = json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            // Makes `#/components/schemas/…` lead to the right place.
            "components": { "schemas": document.pointer("/components/schemas") },
            "allOf": [value],
        });
        let validator = jsonschema::options()
            .should_validate_formats(true)
            .should_ignore_unknown_formats(true)
            .build(&root)
            .map_err(|error| error.to_string())?;
        Ok(Self { value, validator })
    }

    pub(crate) fn is_valid(&self, value: &Value) -> bool {
        self.validator.is_valid(value)
    }

    /// Why a value is not valid.
    pub(crate) fn validate(&self, value: &Value) -> Result<(), String> {
        self.validator.validate(value).map_err(|error| {
            let place = error.instance_path().to_string();
            if place.is_empty() {
                error.to_string()
            } else {
                format!("{error} at {place}")
            }
        })
    }
}
