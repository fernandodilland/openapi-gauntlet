//! Check that a service does what its `OpenAPI` document says.
//!
//! An `OpenAPI` document is a promise: these requests are accepted, and these
//! are the possible responses. This crate generates requests from the document,
//! sends them to an axum router, or any other [tower] service, and checks that
//! the promise holds. It runs inside a normal test, without a network or a port.
//!
//! ```
//! use axum::{Json, Router, extract::Path, routing::get};
//! use openapi_gauntlet::Gauntlet;
//! use serde_json::{Value, json};
//!
//! async fn square(Path(n): Path<i32>) -> Json<Value> {
//!     Json(json!({ "square": i64::from(n) * i64::from(n) }))
//! }
//!
//! # #[tokio::main(flavor = "current_thread")] async fn main() {
//! let document = json!({
//!     "openapi": "3.1.0",
//!     "paths": { "/squares/{n}": { "get": {
//!         "parameters": [{
//!             "name": "n", "in": "path", "required": true,
//!             "schema": { "type": "integer", "format": "int32" }
//!         }],
//!         "responses": {
//!             "200": { "description": "The square", "content": { "application/json": {
//!                 "schema": {
//!                     "type": "object",
//!                     "properties": { "square": { "type": "integer" } },
//!                     "required": ["square"]
//!                 }
//!             }}},
//!             "400": { "description": "Not a number" }
//!         }
//!     }}}
//! });
//! let app = Router::new().route("/squares/{n}", get(square));
//!
//! Gauntlet::new(document).unwrap().run(app).await.assert_ok();
//! # }
//! ```
//!
//! # What is checked
//!
//! Half of the requests are valid. The other half have one mistake, such as a
//! missing parameter, a value of another type or a truncated body. For all of
//! them:
//!
//! - the service neither panics nor answers with a 5xx status;
//! - the status and the content type are documented;
//! - the body matches its schema, including formats such as `date-time`.
//!
//! In addition, requests with a mistake have to be rejected with a 4xx status.
//!
//! A valid request may well be answered with a documented 4xx: the document says
//! that an identifier is a number, but not which ones exist. Operations that
//! never succeeded are [listed](Report::never_succeeded), because little of them
//! has been tested. Use [`Gauntlet::parameter`] to provide values that exist.
//!
//! # Reproducible
//!
//! The same document, seed and version of this crate generate the same requests,
//! so a failure does not come and go. Change the [seed](Gauntlet::seed) to try
//! others.
//!
//! # Limitations
//!
//! - Only `OpenAPI` 3.0 and 3.1, in one document. For YAML, convert it to a
//!   [`serde_json::Value`] first.
//! - Request bodies can be JSON, forms and text. Operations that need anything
//!   else are [skipped](Report::skipped) and listed, never silently ignored.
//! - Response headers, links and callbacks are not checked.
//! - Requests are independent. The service changes its state as usual, so use a
//!   test database.
//!
//! [tower]: https://docs.rs/tower

mod error;
mod gauntlet;
mod generate;
mod mutate;
mod operation;
mod report;
mod request;
mod rng;
mod schema;

pub use error::Error;
pub use gauntlet::Gauntlet;
pub use report::{Failure, Problem, Report, SentRequest, Skipped};

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
