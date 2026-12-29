//! Reads the operations of a document.
use crate::{
    Error,
    schema::{Direction, Schema, normalize, normalize_components, resolve},
};
use http::Method;
use serde_json::{Value, json};

/// A document whose schemas have been normalized for both directions.
#[derive(Debug)]
pub(crate) struct Document {
    old: bool,
    pub(crate) request: Value,
    response: Value,
    pub(crate) operations: Vec<Operation>,
}

#[derive(Debug)]
pub(crate) struct Operation {
    pub(crate) method: Method,
    pub(crate) path: String,
    pub(crate) parameters: Vec<Parameter>,
    pub(crate) body: Option<Body>,
    pub(crate) responses: Vec<Response>,
    /// Why it cannot be tested.
    pub(crate) unsupported: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Location {
    Path,
    Query,
    Header,
    Cookie,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    /// Arrays separated by commas.
    Commas,
    /// Arrays as repeated parameters.
    Repeated,
    /// JSON text.
    Json,
}

#[derive(Debug)]
pub(crate) struct Parameter {
    pub(crate) name: String,
    pub(crate) location: Location,
    pub(crate) required: bool,
    pub(crate) style: Style,
    pub(crate) schema: Schema,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Encoding {
    Json,
    Form,
    Text,
}

#[derive(Debug)]
pub(crate) struct Body {
    pub(crate) content_type: String,
    pub(crate) encoding: Encoding,
    pub(crate) required: bool,
    pub(crate) schema: Schema,
}

#[derive(Debug)]
pub(crate) struct Response {
    /// Such as `200`, `4XX` or `default`.
    pub(crate) status: String,
    /// The schema of each media type. Empty if the content is not documented.
    pub(crate) content: Vec<(String, Option<Schema>)>,
}

impl Operation {
    /// Such as `GET /users/{id}`.
    pub(crate) fn name(&self) -> String {
        format!("{} {}", self.method, self.path)
    }
}

impl Document {
    pub(crate) fn new(document: &Value) -> Result<Self, Error> {
        let version = document["openapi"].as_str().unwrap_or_default();
        let old = version.starts_with("3.0.");
        if !old && !version.starts_with("3.1.") {
            return Err(Error::Version(version.to_owned()));
        }
        let mut result = Self {
            old,
            request: normalize_components(document, old, Direction::Request),
            response: normalize_components(document, old, Direction::Response),
            operations: Vec::new(),
        };
        let paths = document["paths"].as_object();
        for (path, item) in paths.into_iter().flatten() {
            let item = resolve(document, item)?;
            for method in [
                "get", "put", "post", "delete", "options", "head", "patch", "trace",
            ] {
                if let Some(operation) = item.get(method) {
                    let method = method.to_uppercase();
                    let operation = result.operation(document, &method, path, item, operation)?;
                    result.operations.push(operation);
                }
            }
        }
        Ok(result)
    }

    fn operation(
        &self,
        document: &Value,
        method: &str,
        path: &str,
        item: &Value,
        operation: &Value,
    ) -> Result<Operation, Error> {
        let name = format!("{method} {path}");
        let mut result = Operation {
            method: method.parse().unwrap_or_default(),
            path: path.to_owned(),
            parameters: Vec::new(),
            body: None,
            responses: Vec::new(),
            unsupported: None,
        };

        // Those of the operation replace those of the path.
        let mut parameters: Vec<&Value> = Vec::new();
        for list in [&operation["parameters"], &item["parameters"]] {
            for parameter in list.as_array().into_iter().flatten() {
                let parameter = resolve(document, parameter)?;
                let same =
                    |p: &&Value| p["name"] == parameter["name"] && p["in"] == parameter["in"];
                if !parameters.iter().any(same) {
                    parameters.push(parameter);
                }
            }
        }
        for parameter in parameters {
            match self.parameter(&name, parameter)? {
                Ok(parameter) => result.parameters.extend(parameter),
                Err(reason) => result.unsupported = Some(reason),
            }
        }
        if let Some(body) = operation.get("requestBody") {
            match self.body(&name, resolve(document, body)?)? {
                Ok(body) => result.body = body,
                Err(reason) => result.unsupported = Some(reason),
            }
        }
        for (status, response) in operation["responses"].as_object().into_iter().flatten() {
            let response = resolve(document, response)?;
            let mut content = Vec::new();
            for (media_type, media) in response["content"].as_object().into_iter().flatten() {
                let schema = media.get("schema");
                let schema = schema.map(|s| self.schema(&name, s, Direction::Response));
                content.push((media_type.to_ascii_lowercase(), schema.transpose()?));
            }
            result.responses.push(Response {
                status: status.to_ascii_uppercase(),
                content,
            });
        }
        Ok(result)
    }

    fn schema(&self, name: &str, schema: &Value, direction: Direction) -> Result<Schema, Error> {
        let document = match direction {
            Direction::Request => &self.request,
            Direction::Response => &self.response,
        };
        let schema = normalize(document, schema.clone(), self.old, direction);
        Schema::new(document, schema).map_err(|message| Error::Schema {
            operation: name.to_owned(),
            message,
        })
    }

    /// Reads a parameter. Returns nothing for optional ones that are not
    /// supported, and the reason if it is required.
    fn parameter(
        &self,
        operation: &str,
        parameter: &Value,
    ) -> Result<Result<Option<Parameter>, String>, Error> {
        let name = parameter["name"].as_str().unwrap_or_default();
        let required = parameter["required"] == true;
        let unsupported = |what: &str| {
            Ok(if required {
                Err(format!("the parameter {name:?} {what}"))
            } else {
                Ok(None)
            })
        };
        let (location, default) = match parameter["in"].as_str() {
            Some("path") => (Location::Path, "simple"),
            Some("query") => (Location::Query, "form"),
            Some("header") => {
                // The specification says to ignore them.
                if ["accept", "content-type", "authorization"]
                    .contains(&name.to_ascii_lowercase().as_str())
                {
                    return Ok(Ok(None));
                }
                (Location::Header, "simple")
            }
            Some("cookie") => (Location::Cookie, "form"),
            _ => return unsupported("is in an unknown place"),
        };
        let content = parameter["content"]
            .as_object()
            .and_then(|c| c.iter().next());
        let (style, schema) = if let Some((media_type, media)) = content {
            if !is_json(media_type) {
                return unsupported("is not JSON");
            }
            (Style::Json, media.get("schema"))
        } else {
            let style = parameter["style"].as_str().unwrap_or(default);
            if style != default {
                return unsupported("has a style that is not supported");
            }
            let explode = parameter["explode"].as_bool().unwrap_or(style == "form");
            let repeated = explode && location == Location::Query;
            let style = if repeated {
                Style::Repeated
            } else {
                Style::Commas
            };
            (style, parameter.get("schema"))
        };
        let schema = schema.cloned().unwrap_or(json!({ "type": "string" }));
        let schema = self.schema(operation, &schema, Direction::Request)?;
        Ok(Ok(Some(Parameter {
            name: name.to_owned(),
            location,
            required,
            style,
            schema,
        })))
    }

    fn body(&self, operation: &str, body: &Value) -> Result<Result<Option<Body>, String>, Error> {
        let required = body["required"] == true;
        let content = body["content"].as_object();
        for (media_type, media) in content.into_iter().flatten() {
            let plain = essence(media_type);
            let encoding = if is_json(&plain) {
                Encoding::Json
            } else if plain == "application/x-www-form-urlencoded" {
                Encoding::Form
            } else if plain == "text/plain" {
                Encoding::Text
            } else {
                continue;
            };
            let schema = media.get("schema").cloned().unwrap_or(Value::Bool(true));
            let schema = self.schema(operation, &schema, Direction::Request)?;
            let content_type = media_type.clone();
            return Ok(Ok(Some(Body {
                content_type,
                encoding,
                required,
                schema,
            })));
        }
        let types: Vec<_> = content
            .into_iter()
            .flatten()
            .map(|(t, _)| t.as_str())
            .collect();
        let types = types.join(", ");
        Ok(if required {
            Err(format!("the body is {types}"))
        } else {
            Ok(None)
        })
    }
}

/// A media type without its parameters.
pub(crate) fn essence(media_type: &str) -> String {
    media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}

pub(crate) fn is_json(media_type: &str) -> bool {
    let media_type = essence(media_type);
    media_type == "application/json" || media_type.ends_with("+json")
}
