use crate::{
    Error, Failure, Problem, Report, SentRequest, Skipped,
    operation::{Document, Operation, Response, essence, is_json},
    request::{Builder, Plan},
    rng::Rng,
};
use bytes::Bytes;
use futures_util::FutureExt;
use http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode, header};
use http_body::Body as HttpBody;
use http_body_util::{BodyExt, Full};
use serde_json::Value;
use std::{any::Any, collections::BTreeMap, fmt::Display, panic::AssertUnwindSafe};
use tower_service::Service;

/// Generates requests from an `OpenAPI` document and checks the responses.
#[derive(Debug)]
#[must_use = "nothing is tested until `run` is called"]
pub struct Gauntlet {
    document: Document,
    seed: u64,
    cases: usize,
    base_path: String,
    headers: HeaderMap,
    values: Vec<(String, String)>,
    skip: Vec<String>,
    allowed: Vec<u16>,
}

impl Gauntlet {
    /// Reads a document.
    ///
    /// # Errors
    ///
    /// Returns an error if the version is not supported, or if a reference or a
    /// schema is not valid.
    #[allow(clippy::needless_pass_by_value)] // Leaves room to keep it.
    pub fn new(document: Value) -> Result<Self, Error> {
        Ok(Self {
            document: Document::new(&document)?,
            seed: 0,
            cases: 50,
            base_path: String::new(),
            headers: HeaderMap::new(),
            values: Vec::new(),
            skip: Vec::new(),
            allowed: Vec::new(),
        })
    }

    /// Selects other requests. The default is zero.
    pub fn seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    /// How many valid requests to send per operation, and how many with a
    /// mistake. The default is 50 of each.
    pub fn cases(mut self, cases: usize) -> Self {
        self.cases = cases;
        self
    }

    /// Goes before every path, such as `/api/v1`. The `servers` of the document
    /// are not used.
    pub fn base_path(mut self, path: impl Into<String>) -> Self {
        self.base_path = path.into();
        self
    }

    /// Adds a header to every request, for example to log in.
    ///
    /// The values of `Authorization` and `Cookie`, and those marked as
    /// sensitive, do not appear in the report.
    pub fn header(mut self, name: HeaderName, value: HeaderValue) -> Self {
        self.headers.insert(name, value);
        self
    }

    /// Uses this value for a parameter in all valid requests, such as the
    /// identifier of something that exists.
    pub fn parameter(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.values.push((name.into(), value.into()));
        self
    }

    /// Leaves out an operation, such as `DELETE /users/{id}`.
    pub fn skip(mut self, operation: impl Into<String>) -> Self {
        self.skip.push(operation.into());
        self
    }

    /// Accepts a status in every operation even if it is not documented, such as
    /// the 422 that axum returns for bodies that do not match.
    ///
    /// Server errors are always reported.
    pub fn allow_status(mut self, status: u16) -> Self {
        self.allowed.push(status);
        self
    }

    /// Sends the requests, one after another.
    ///
    /// The service is cloned for every request, as servers do.
    pub async fn run<S, B>(&self, service: S) -> Report
    where
        S: Service<Request<Full<Bytes>>, Response = http::Response<B>> + Clone,
        S::Error: Display,
        B: HttpBody,
        B::Error: Display,
    {
        let mut report = Report {
            seed: self.seed,
            requests: 0,
            failures: Vec::new(),
            skipped: Vec::new(),
            never_succeeded: Vec::new(),
        };
        for operation in &self.document.operations {
            let name = operation.name();
            if self.skip.contains(&name) {
                let reason = "as requested".to_owned();
                report.skipped.push(Skipped {
                    operation: name,
                    reason,
                });
            } else if let Err(reason) = self.test(operation, &service, &mut report).await {
                report.skipped.push(Skipped {
                    operation: name,
                    reason,
                });
            }
        }
        report
    }

    /// Tests an operation. Fails with the reason if it is not possible.
    async fn test<S, B>(
        &self,
        operation: &Operation,
        service: &S,
        report: &mut Report,
    ) -> Result<(), String>
    where
        S: Service<Request<Full<Bytes>>, Response = http::Response<B>> + Clone,
        S::Error: Display,
        B: HttpBody,
        B::Error: Display,
    {
        if let Some(reason) = &operation.unsupported {
            return Err(reason.clone());
        }
        let name = operation.name();
        let mut rng = Rng::new(self.seed, &name);
        let builder = Builder {
            document: &self.document.request,
            operation,
            base_path: &self.base_path,
            headers: &self.headers,
            values: &self.values,
        };
        let mut succeeded = false;
        // The shortest request for each kind of problem and status.
        let mut found: BTreeMap<(u8, u16), Failure> = BTreeMap::new();
        for i in 0..self.cases * 2 {
            let plan = builder.valid(&mut rng)?;
            let (plan, mistake) = if i % 2 == 0 {
                (plan, None)
            } else if let Some((plan, mistake)) = builder.invalid(plan, &mut rng) {
                (plan, Some(mistake))
            } else {
                continue;
            };
            let (request, sent) = prepare(&builder, &plan)?;
            report.requests += 1;
            let (status, body, problem) = match send(service.clone(), request).await {
                Err(problem) => (None, Bytes::new(), Some(problem)),
                Ok((parts, body)) => {
                    let ok = parts.status.is_success() || parts.status.is_redirection();
                    succeeded |= mistake.is_none() && ok;
                    let problem = self.check(operation, &parts, &body, mistake);
                    (Some(parts.status), body, problem)
                }
            };
            let Some(problem) = problem else { continue };
            let key = (kind(&problem), status.map_or(0, |s| s.as_u16()));
            if found
                .get(&key)
                .is_none_or(|old| sent.size() < old.request.size())
            {
                let operation = name.clone();
                let body = body.to_vec();
                found.insert(
                    key,
                    Failure {
                        operation,
                        problem,
                        request: sent,
                        status,
                        body,
                    },
                );
            }
        }
        report.failures.extend(found.into_values());
        if !succeeded && self.cases > 0 {
            report.never_succeeded.push(name);
        }
        Ok(())
    }

    /// Compares a response with the document.
    fn check(
        &self,
        operation: &Operation,
        parts: &http::response::Parts,
        body: &Bytes,
        mistake: Option<String>,
    ) -> Option<Problem> {
        let status = parts.status;
        if status.is_server_error() {
            return Some(Problem::ServerError);
        }
        if let Some(mistake) = mistake.filter(|_| !status.is_client_error()) {
            return Some(Problem::AcceptedMistake(mistake));
        }
        let Some(response) = documented(&operation.responses, status) else {
            let allowed = self.allowed.contains(&status.as_u16());
            return (!allowed).then_some(Problem::UndocumentedStatus);
        };
        if response.content.is_empty() || operation.method == Method::HEAD {
            return None;
        }
        let found = parts.headers.get(header::CONTENT_TYPE);
        let found = found
            .and_then(|v| v.to_str().ok())
            .map(essence)
            .unwrap_or_default();
        let Some((_, schema)) = media_type(&response.content, &found) else {
            return Some(Problem::UndocumentedContentType(found));
        };
        let schema = schema.as_ref().filter(|_| is_json(&found))?;
        let value: Value = match serde_json::from_slice(body) {
            Ok(value) => value,
            Err(error) => return Some(Problem::InvalidBody(format!("not JSON: {error}"))),
        };
        schema.validate(&value).err().map(Problem::InvalidBody)
    }
}

fn prepare(
    builder: &Builder<'_>,
    plan: &Plan,
) -> Result<(Request<Full<Bytes>>, SentRequest), String> {
    let request = builder
        .build(plan)
        .map_err(|error| format!("cannot build it: {error}"))?;
    let sent = SentRequest {
        method: request.method().clone(),
        uri: request.uri().clone(),
        headers: request.headers().clone(),
        body: plan.body().to_vec(),
    };
    Ok((request, sent))
}

/// Calls the service and reads the whole response.
async fn send<S, B>(
    mut service: S,
    request: Request<Full<Bytes>>,
) -> Result<(http::response::Parts, Bytes), Problem>
where
    S: Service<Request<Full<Bytes>>, Response = http::Response<B>>,
    S::Error: Display,
    B: HttpBody,
    B::Error: Display,
{
    let failed = |error: &dyn Display| Problem::Service(error.to_string());
    let call = async {
        let ready = std::future::poll_fn(|context| service.poll_ready(context)).await;
        ready.map_err(|error| failed(&error))?;
        let response = service
            .call(request)
            .await
            .map_err(|error| failed(&error))?;
        let (parts, body) = response.into_parts();
        let body = body.collect().await.map_err(|error| failed(&error))?;
        Ok((parts, body.to_bytes()))
    };
    // The clone of the service is not used again after a panic.
    AssertUnwindSafe(call)
        .catch_unwind()
        .await
        .unwrap_or_else(|panic| Err(Problem::Panic(message(panic.as_ref()))))
}

fn message(panic: &(dyn Any + Send)) -> String {
    let text = panic.downcast_ref::<&str>().map(ToString::to_string);
    text.or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_default()
}

/// Finds the response for a status: exact, by range or the default one.
fn documented(responses: &[Response], status: StatusCode) -> Option<&Response> {
    let range = format!("{}XX", status.as_u16() / 100);
    [status.as_str(), &range, "DEFAULT"]
        .iter()
        .find_map(|key| responses.iter().find(|response| response.status == *key))
}

/// Finds a content type: exact or, failing that, by a range such as `text/*`.
fn media_type<'a, T>(content: &'a [(String, T)], found: &str) -> Option<&'a (String, T)> {
    let kind = found.split('/').next().unwrap_or_default();
    let range = format!("{kind}/*");
    [found, &range, "*/*"]
        .iter()
        .find_map(|wanted| content.iter().find(|(name, _)| essence(name) == *wanted))
}

fn kind(problem: &Problem) -> u8 {
    match problem {
        Problem::Panic(_) => 0,
        Problem::Service(_) => 1,
        Problem::ServerError => 2,
        Problem::AcceptedMistake(_) => 3,
        Problem::UndocumentedStatus => 4,
        Problem::UndocumentedContentType(_) => 5,
        Problem::InvalidBody(_) => 6,
    }
}
