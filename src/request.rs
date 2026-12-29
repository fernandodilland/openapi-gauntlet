//! Builds HTTP requests.
use crate::{
    generate::generate,
    mutate::invalidate,
    operation::{Body, Encoding, Location, Operation, Parameter, Style},
    rng::Rng,
};
use bytes::Bytes;
use http::{HeaderMap, HeaderName, HeaderValue, Request, Uri, header};
use http_body_util::Full;
use serde_json::Value;
use std::fmt::Write as _;

/// What to put into a request, before it is written as HTTP.
#[derive(Debug, Clone)]
pub(crate) struct Plan {
    /// The text of every parameter that is sent, several for repeated ones.
    parameters: Vec<Option<Vec<String>>>,
    body: Option<Vec<u8>>,
}

impl Plan {
    pub(crate) fn body(&self) -> &[u8] {
        self.body.as_deref().unwrap_or_default()
    }
}

pub(crate) struct Builder<'a> {
    pub(crate) document: &'a Value,
    pub(crate) operation: &'a Operation,
    pub(crate) base_path: &'a str,
    pub(crate) headers: &'a HeaderMap,
    /// Values given by the user.
    pub(crate) values: &'a [(String, String)],
}

impl Builder<'_> {
    /// Chooses values for a valid request. Fails with the name of what cannot be
    /// generated.
    pub(crate) fn valid(&self, rng: &mut Rng) -> Result<Plan, String> {
        let mut parameters = Vec::new();
        for parameter in &self.operation.parameters {
            let given = self.values.iter().find(|(name, _)| *name == parameter.name);
            let text = if let Some((_, value)) = given {
                Some(vec![value.clone()])
            } else {
                let sent = parameter.required || rng.one_in(2);
                let text = sent.then(|| self.parameter(parameter, rng)).flatten();
                if parameter.required && text.is_none() {
                    return Err(format!(
                        "cannot generate the parameter {:?}",
                        parameter.name
                    ));
                }
                text
            };
            parameters.push(text);
        }
        let body = match &self.operation.body {
            Some(body) if body.required || !rng.one_in(4) => {
                let value = generate(self.document, &body.schema, rng);
                match value.and_then(|value| encode(body, &value)) {
                    None if body.required => return Err("cannot generate the body".into()),
                    body => body,
                }
            }
            _ => None,
        };
        Ok(Plan { parameters, body })
    }

    fn parameter(&self, parameter: &Parameter, rng: &mut Rng) -> Option<Vec<String>> {
        (0..20).find_map(|_| {
            let value = generate(self.document, &parameter.schema, rng)?;
            let text = write(parameter, &value)?;
            // What is written must not have another meaning, like a null.
            let fits = |t: &String| match parameter.location {
                Location::Path => !matches!(t.as_str(), "" | "." | ".."),
                Location::Query => true,
                Location::Header => {
                    HeaderValue::from_str(t).is_ok() && t.trim() == t && t.is_ascii()
                }
                Location::Cookie => t
                    .bytes()
                    .all(|b| b.is_ascii_graphic() && !b"\",;\\".contains(&b)),
            };
            text.iter().all(fits).then_some(text)
        })
    }

    /// Introduces a mistake into a valid request. Returns what it is.
    pub(crate) fn invalid(&self, mut plan: Plan, rng: &mut Rng) -> Option<(Plan, String)> {
        let body = self
            .operation
            .body
            .as_ref()
            .filter(|body| body.encoding == Encoding::Json);
        let places = self.operation.parameters.len() + if body.is_some() { 3 } else { 0 };
        if places == 0 {
            return None;
        }
        for _ in 0..30 {
            let place = rng.below(places);
            let Some(parameter) = self.operation.parameters.get(place) else {
                if let Some((bytes, mistake)) = body.and_then(|b| self.invalid_body(b, rng)) {
                    plan.body = bytes;
                    return Some((plan, mistake));
                }
                continue;
            };
            let name = &parameter.name;
            if parameter.required && parameter.location != Location::Path && rng.one_in(2) {
                plan.parameters[place] = None;
                return Some((plan, format!("the parameter {name:?} is missing")));
            }
            let wrong = ["not-valid", "-1", "0.5", "99999999999999999999", "true"];
            let wrong = rng.pick(&wrong).copied().unwrap_or_default();
            if parameter.style != Style::Json && !accepts(parameter, wrong) {
                plan.parameters[place] = Some(vec![wrong.to_owned()]);
                return Some((plan, format!("the parameter {name:?} is {wrong:?}")));
            }
        }
        None
    }

    fn invalid_body(&self, body: &Body, rng: &mut Rng) -> Option<(Option<Vec<u8>>, String)> {
        match rng.below(8) {
            0 if body.required => Some((None, "the body is missing".into())),
            1 => Some((
                Some(b"{\"truncated\": ".to_vec()),
                "the body is not valid JSON".into(),
            )),
            _ => {
                let value = generate(self.document, &body.schema, rng)?;
                let (value, mistake) = invalidate(&value, &body.schema, rng)?;
                Some((Some(value.to_string().into_bytes()), mistake))
            }
        }
    }

    /// Writes a request.
    pub(crate) fn build(&self, plan: &Plan) -> Result<Request<Full<Bytes>>, http::Error> {
        let mut path = format!("{}{}", self.base_path, self.operation.path);
        let mut query = String::new();
        let mut cookies = String::new();
        let mut headers = HeaderMap::new();
        for (parameter, texts) in self.operation.parameters.iter().zip(&plan.parameters) {
            let name = &parameter.name;
            for text in texts.iter().flatten() {
                match parameter.location {
                    Location::Path => {
                        path = path.replace(&format!("{{{name}}}"), &percent_encode(text));
                    }
                    Location::Query => {
                        let sign = if query.is_empty() { '?' } else { '&' };
                        let (name, text) = (percent_encode(name), percent_encode(text));
                        let _ = write!(query, "{sign}{name}={text}");
                    }
                    Location::Header => {
                        headers.append(HeaderName::try_from(name)?, HeaderValue::try_from(text)?);
                    }
                    Location::Cookie => {
                        let separator = if cookies.is_empty() { "" } else { "; " };
                        let _ = write!(cookies, "{separator}{name}={text}");
                    }
                }
            }
        }
        if !cookies.is_empty() {
            headers.insert(header::COOKIE, HeaderValue::try_from(cookies)?);
        }
        if let (Some(body), Some(_)) = (&self.operation.body, &plan.body) {
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::try_from(&body.content_type)?,
            );
        }
        for (name, value) in self.headers {
            headers.insert(name, value.clone());
        }
        let body = Bytes::from(plan.body.clone().unwrap_or_default());
        let uri = Uri::try_from(path + &query)?;
        let mut request = Request::new(Full::new(body));
        *request.method_mut() = self.operation.method.clone();
        *request.uri_mut() = uri;
        *request.headers_mut() = headers;
        Ok(request)
    }
}

/// Whether some reading of the text matches the schema of the parameter.
fn accepts(parameter: &Parameter, text: &str) -> bool {
    let string = Value::String(text.to_owned());
    let scalar: Option<Value> = serde_json::from_str(text).ok();
    let readings = [Some(string), scalar];
    readings.into_iter().flatten().any(|value| {
        let list = Value::Array(vec![value.clone()]);
        parameter.schema.is_valid(&value) || parameter.schema.is_valid(&list)
    })
}

/// The text of a parameter. Fails for values that cannot be written.
fn write(parameter: &Parameter, value: &Value) -> Option<Vec<String>> {
    if parameter.style == Style::Json {
        return Some(vec![value.to_string()]);
    }
    let scalar = |value: &Value| match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
        _ => None,
    };
    let Value::Array(items) = value else {
        return Some(vec![scalar(value)?]);
    };
    let items: Vec<_> = items.iter().map(scalar).collect::<Option<_>>()?;
    match parameter.style {
        // An empty array cannot be told apart from a missing one.
        _ if items.is_empty() => None,
        Style::Repeated => Some(items),
        _ if items.iter().any(|item| item.contains(',')) => None,
        _ => Some(vec![items.join(",")]),
    }
}

/// The bytes of a body. Fails for forms with nested values.
fn encode(body: &Body, value: &Value) -> Option<Vec<u8>> {
    match body.encoding {
        Encoding::Json => Some(value.to_string().into_bytes()),
        Encoding::Text => Some(value.as_str()?.to_owned().into_bytes()),
        Encoding::Form => {
            let mut form = String::new();
            for (name, value) in value.as_object()? {
                let text = match value {
                    Value::String(text) => text.clone(),
                    Value::Number(_) | Value::Bool(_) => value.to_string(),
                    _ => return None,
                };
                let separator = if form.is_empty() { "" } else { "&" };
                let _ = write!(
                    form,
                    "{separator}{}={}",
                    percent_encode(name),
                    percent_encode(&text)
                );
            }
            Some(form.into_bytes())
        }
    }
}

/// Encodes everything but the unreserved characters.
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}
