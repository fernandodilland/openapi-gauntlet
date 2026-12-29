use http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use std::fmt;

/// The result of a run.
///
/// Its [`Display`](fmt::Display) form describes the failures for people.
#[derive(Debug, Clone)]
#[must_use = "call `assert_ok` to fail the test if something is wrong"]
pub struct Report {
    pub(crate) seed: u64,
    pub(crate) requests: usize,
    pub(crate) failures: Vec<Failure>,
    pub(crate) skipped: Vec<Skipped>,
    pub(crate) never_succeeded: Vec<String>,
}

impl Report {
    /// Whether everything that was tested is as documented.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.failures.is_empty()
    }

    /// Fails the test if something is not as documented.
    ///
    /// # Panics
    ///
    /// Panics with the description of all failures if there are any, or if no
    /// request was sent at all, because then nothing was tested.
    #[track_caller]
    pub fn assert_ok(&self) {
        assert!(self.requests > 0, "no operation could be tested\n\n{self}");
        assert!(
            self.is_ok(),
            "the service does not match its OpenAPI document\n\n{self}"
        );
    }

    /// How many requests were sent.
    #[must_use]
    pub fn requests(&self) -> usize {
        self.requests
    }

    /// What is not as documented: the shortest request for each kind of problem
    /// of each operation.
    #[must_use]
    pub fn failures(&self) -> &[Failure] {
        &self.failures
    }

    /// The operations that could not be tested.
    #[must_use]
    pub fn skipped(&self) -> &[Skipped] {
        &self.skipped
    }

    /// The operations, such as `GET /users/{id}`, for which no valid request got
    /// a 2xx or 3xx response. Little of them has been tested.
    #[must_use]
    pub fn never_succeeded(&self) -> &[String] {
        &self.never_succeeded
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, failure) in self.failures.iter().enumerate() {
            writeln!(f, "{}. {failure}", i + 1)?;
        }
        for Skipped { operation, reason } in &self.skipped {
            writeln!(f, "skipped {operation}: {reason}")?;
        }
        for operation in &self.never_succeeded {
            writeln!(f, "never succeeded: {operation}")?;
        }
        let (requests, failures) = (self.requests, self.failures.len());
        write!(
            f,
            "{requests} requests, {failures} problems, seed {}",
            self.seed
        )
    }
}

/// An operation that could not be tested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub(crate) operation: String,
    pub(crate) reason: String,
}

impl Skipped {
    /// The operation, such as `POST /files`.
    #[must_use]
    pub fn operation(&self) -> &str {
        &self.operation
    }

    /// Why it was skipped.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

/// Something that is not as documented.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Problem {
    /// The service panicked.
    Panic(String),
    /// The service returned an error instead of a response, or its body broke.
    Service(String),
    /// The status is 5xx.
    ServerError,
    /// A request with a mistake was not rejected with a 4xx status.
    AcceptedMistake(String),
    /// The document does not mention the status.
    UndocumentedStatus,
    /// The document does not mention the content type for this status.
    UndocumentedContentType(String),
    /// The body does not match its schema, or is not JSON.
    InvalidBody(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Panic(message) => write!(f, "the service panicked: {message}"),
            Self::Service(message) => write!(f, "the service failed: {message}"),
            Self::ServerError => f.write_str("server error"),
            Self::AcceptedMistake(mistake) => {
                write!(f, "an invalid request was not rejected: {mistake}")
            }
            Self::UndocumentedStatus => f.write_str("the status is not documented"),
            Self::UndocumentedContentType(found) => {
                write!(
                    f,
                    "the content type {found:?} is not documented for this status"
                )
            }
            Self::InvalidBody(reason) => write!(f, "the body does not match its schema: {reason}"),
        }
    }
}

/// A request whose response is not as documented.
#[derive(Debug, Clone)]
pub struct Failure {
    pub(crate) operation: String,
    pub(crate) problem: Problem,
    pub(crate) request: SentRequest,
    pub(crate) status: Option<StatusCode>,
    pub(crate) body: Vec<u8>,
}

impl Failure {
    /// The operation, such as `GET /users/{id}`.
    #[must_use]
    pub fn operation(&self) -> &str {
        &self.operation
    }

    /// What is wrong.
    #[must_use]
    pub fn problem(&self) -> &Problem {
        &self.problem
    }

    /// The request that shows it.
    #[must_use]
    pub fn request(&self) -> &SentRequest {
        &self.request
    }

    /// The status of the response, if there was one.
    #[must_use]
    pub fn status(&self) -> Option<StatusCode> {
        self.status
    }

    /// The body of the response.
    #[must_use]
    pub fn body(&self) -> &[u8] {
        &self.body
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{}: {}", self.operation, self.problem)?;
        writeln!(f, "   > {} {}", self.request.method, self.request.uri)?;
        for (name, value) in &self.request.headers {
            // The report often ends up in public logs.
            let secret = value.is_sensitive()
                || [
                    header::AUTHORIZATION,
                    header::COOKIE,
                    header::PROXY_AUTHORIZATION,
                ]
                .contains(name);
            let value = if secret {
                "(hidden)".into()
            } else {
                excerpt(value.as_bytes())
            };
            writeln!(f, "   > {name}: {value}")?;
        }
        if !self.request.body.is_empty() {
            writeln!(f, "   > {}", excerpt(&self.request.body))?;
        }
        if let Some(status) = self.status {
            writeln!(f, "   < {status}")?;
        }
        if !self.body.is_empty() {
            writeln!(f, "   < {}", excerpt(&self.body))?;
        }
        Ok(())
    }
}

/// The start of a text, on a single line.
fn excerpt(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut out: String = text
        .chars()
        .take(500)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if text.chars().nth(500).is_some() {
        out.push('…');
    }
    out
}

/// A request as it was sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentRequest {
    pub(crate) method: Method,
    pub(crate) uri: Uri,
    pub(crate) headers: HeaderMap<HeaderValue>,
    pub(crate) body: Vec<u8>,
}

impl SentRequest {
    /// The method.
    #[must_use]
    pub fn method(&self) -> &Method {
        &self.method
    }

    /// The path and the query.
    #[must_use]
    pub fn uri(&self) -> &Uri {
        &self.uri
    }

    /// The headers.
    #[must_use]
    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    /// The body.
    #[must_use]
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// Used to report the simplest of several requests.
    pub(crate) fn size(&self) -> usize {
        self.uri.to_string().len() + self.headers.len() * 16 + self.body.len()
    }
}
