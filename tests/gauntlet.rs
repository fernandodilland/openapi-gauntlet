//! Services with and without mistakes.
use axum::{
    Form, Json, Router,
    extract::{Path, Query},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use openapi_gauntlet::{Error, Gauntlet, Problem, Report};
use proptest::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

#[allow(clippy::needless_pass_by_value)]
fn document(path: &str, operation: Value) -> Value {
    let method = if operation.get("requestBody").is_some() {
        "post"
    } else {
        "get"
    };
    json!({ "openapi": "3.1.0", "paths": { path: { method: operation } } })
}

fn json_body(schema: &Value) -> Value {
    json!({ "required": true, "content": { "application/json": { "schema": schema } } })
}

async fn run(document: Value, app: Router) -> Report {
    Gauntlet::new(document).unwrap().run(app).await
}

fn problems(report: &Report) -> Vec<&Problem> {
    report
        .failures()
        .iter()
        .map(openapi_gauntlet::Failure::problem)
        .collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewUser {
    name: String,
    age: Option<u8>,
    #[serde(default)]
    tags: Vec<String>,
}

fn users() -> Value {
    json!({
        "openapi": "3.0.3",
        "paths": { "/users": {
            "parameters": [{ "$ref": "#/components/parameters/trace" }],
            "post": {
                "requestBody": { "$ref": "#/components/requestBodies/user" },
                "responses": {
                    "201": { "description": "", "content": { "application/json": {
                        "schema": { "$ref": "#/components/schemas/User" }
                    }}},
                    "4XX": { "description": "" }
                }
            },
            "get": {
                "parameters": [
                    { "name": "limit", "in": "query", "required": true,
                      "schema": { "type": "integer", "minimum": 1, "maximum": 100 } }
                ],
                "responses": {
                    "200": { "description": "", "content": { "application/json": {
                        "schema": { "type": "array", "items": { "$ref": "#/components/schemas/User" } }
                    }}},
                    "400": { "description": "" }
                }
            }
        }},
        "components": {
            "parameters": { "trace": {
                "name": "X-Trace", "in": "header", "required": true,
                "schema": { "type": "string", "format": "uuid" }
            }},
            "requestBodies": { "user": {
                "required": true,
                "content": { "application/json": { "schema": { "$ref": "#/components/schemas/User" } } }
            }},
            "schemas": { "User": {
                "type": "object",
                "additionalProperties": false,
                "required": ["id", "name"],
                "properties": {
                    "id": { "type": "integer", "readOnly": true },
                    "name": { "type": "string", "minLength": 1, "maxLength": 40 },
                    "age": { "type": "integer", "minimum": 0, "maximum": 255, "nullable": true },
                    "tags": { "type": "array", "items": { "type": "string" }, "writeOnly": true }
                }
            }}
        }
    })
}

/// Checks the header by hand. Returns whether it is acceptable.
fn traced(headers: &HeaderMap) -> bool {
    let trace = headers.get("x-trace").and_then(|v| v.to_str().ok());
    trace.is_some_and(|t| t.len() == 36 && t.split('-').count() == 5)
}

async fn create(headers: HeaderMap, Json(user): Json<NewUser>) -> Response {
    let long = user.name.chars().count() > 40;
    if !traced(&headers) || user.name.is_empty() || long || user.tags.len() > 1000 {
        return StatusCode::BAD_REQUEST.into_response();
    }
    (
        StatusCode::CREATED,
        Json(json!({ "id": 1, "name": user.name, "age": user.age })),
    )
        .into_response()
}

async fn list(headers: HeaderMap, Query(query): Query<Value>) -> Response {
    let limit = query["limit"].as_str().and_then(|l| l.parse::<u8>().ok());
    match limit.filter(|l| (1..=100).contains(l) && traced(&headers)) {
        Some(n) => Json(vec![json!({ "id": n, "name": "Ana" }); 2]).into_response(),
        None => StatusCode::BAD_REQUEST.into_response(),
    }
}

#[tokio::test]
async fn a_correct_service_passes() {
    let app = Router::new().route("/users", post(create).get(list));
    for seed in 0..5 {
        let report = Gauntlet::new(users())
            .unwrap()
            .seed(seed)
            .run(app.clone())
            .await;
        report.assert_ok();
        assert_eq!(report.requests(), 200);
        assert!(
            report.skipped().is_empty() && report.never_succeeded().is_empty(),
            "{report}"
        );
    }
}

#[tokio::test]
async fn panics_and_server_errors_are_found() {
    async fn handler(Path(n): Path<i32>) -> String {
        assert_ne!(n, i32::MAX, "too big");
        (n + 1).to_string()
    }
    let number = json!({
        "parameters": [{ "name": "n", "in": "path", "required": true,
                         "schema": { "type": "integer", "format": "int32" } }],
        "responses": { "200": { "description": "" }, "400": { "description": "" } }
    });
    let app = Router::new().route("/{n}", get(handler));
    let report = run(document("/{n}", number), app).await;
    let [Problem::Panic(message)] = problems(&report)[..] else {
        panic!("{report}")
    };
    assert!(message.contains("too big"));
    assert_eq!(report.failures()[0].request().uri(), "/2147483647");
    assert_eq!(report.failures()[0].status(), None);

    let ok = json!({ "responses": { "500": { "description": "" } } });
    let app = Router::new().route("/", get(async || StatusCode::INTERNAL_SERVER_ERROR));
    assert_eq!(
        problems(&run(document("/", ok), app).await),
        [&Problem::ServerError]
    );
}

#[tokio::test]
async fn responses_must_match_the_document() {
    let documented = json!({ "responses": { "200": { "description": "", "content": {
        "application/json": { "schema": {
            "type": "object", "required": ["at"],
            "properties": { "at": { "type": "string", "format": "date-time" } }
        }}
    }}}});
    let check = |response: fn() -> Response| {
        run(
            document("/", documented.clone()),
            Router::new().route("/", get(async move || response())),
        )
    };
    assert!(
        check(|| Json(json!({ "at": "2026-12-29T10:00:00Z" })).into_response())
            .await
            .is_ok()
    );

    let report = check(|| Json(json!({ "at": "yesterday" })).into_response()).await;
    let [Problem::InvalidBody(reason)] = problems(&report)[..] else {
        panic!("{report}")
    };
    assert!(
        reason.contains("date-time") && reason.contains("/at"),
        "{reason}"
    );

    let report = check(|| "{}".into_response()).await;
    assert_eq!(
        problems(&report),
        [&Problem::UndocumentedContentType("text/plain".into())]
    );
    let report = check(|| StatusCode::ACCEPTED.into_response()).await;
    assert_eq!(problems(&report), [&Problem::UndocumentedStatus]);
    let report = check(|| ([("content-type", "application/json")], "{").into_response()).await;
    assert!(matches!(problems(&report)[..], [Problem::InvalidBody(_)]));
}

#[tokio::test]
async fn accepted_mistakes_are_found() {
    let schema = json!({
        "type": "object", "required": ["email"],
        "properties": { "email": { "type": "string", "format": "email" } }
    });
    let operation = json!({
        "requestBody": json_body(&schema),
        "responses": { "200": { "description": "" }, "4XX": { "description": "" } }
    });
    let app = Router::new().route("/", post(async |Json(_): Json<Value>| "saved"));
    let report = run(document("/", operation), app).await;
    let [Problem::AcceptedMistake(mistake)] = problems(&report)[..] else {
        panic!("{report}")
    };
    assert_ne!(mistake, "");
    let text = report.to_string();
    assert!(
        text.contains("POST /: an invalid request was not rejected"),
        "{text}"
    );
}

#[tokio::test]
async fn undocumented_statuses_can_be_allowed_but_not_server_errors() {
    let operation = json!({ "responses": { "200": { "description": "" } } });
    let teapot = Router::new().route("/", get(async || StatusCode::IM_A_TEAPOT));
    let broken = Router::new().route("/", get(async || StatusCode::BAD_GATEWAY));
    let gauntlet = Gauntlet::new(document("/", operation))
        .unwrap()
        .allow_status(418)
        .allow_status(502);
    assert!(gauntlet.run(teapot).await.is_ok());
    assert!(!gauntlet.run(broken).await.is_ok());
}

#[tokio::test]
async fn parameters_of_every_kind_arrive_intact() {
    #[derive(Deserialize)]
    struct Filter {
        #[serde(rename = "q&a")]
        text: String,
        list: String,
        json: String,
    }
    async fn handler(
        Path(id): Path<String>,
        Query(filter): Query<Filter>,
        headers: HeaderMap,
    ) -> Result<&'static str, StatusCode> {
        let cookie = headers
            .get("cookie")
            .and_then(|c| c.to_str().ok())
            .unwrap_or_default();
        let mode = cookie.strip_prefix("mode=");
        let object: Value =
            serde_json::from_str(&filter.json).map_err(|_| StatusCode::BAD_REQUEST)?;
        // With the special characters of generated texts.
        let ok = id.chars().count() == 5
            && filter.text.chars().count() == 5
            && filter.list.split(',').all(|n| n.parse::<i64>().is_ok())
            && object["a"].is_boolean()
            && ["on", "off"].contains(&mode.unwrap_or_default());
        std::future::ready(if ok {
            Ok("ok")
        } else {
            Err(StatusCode::BAD_REQUEST)
        })
        .await
    }
    let text = json!({ "type": "string", "minLength": 5, "maxLength": 5 });
    let object = json!({ "type": "object", "required": ["a"], "properties": { "a": { "type": "boolean" } } });
    let operation = json!({
        "parameters": [
            { "name": "id", "in": "path", "required": true, "schema": text },
            { "name": "q&a", "in": "query", "required": true, "schema": text },
            { "name": "list", "in": "query", "required": true, "explode": false,
              "schema": { "type": "array", "minItems": 1, "items": { "type": "integer" } } },
            { "name": "json", "in": "query", "required": true,
              "content": { "application/json": { "schema": object } } },
            { "name": "mode", "in": "cookie", "required": true, "schema": { "enum": ["on", "off"] } },
            { "name": "deep", "in": "query", "style": "deepObject", "schema": object }
        ],
        "responses": { "200": { "description": "", "content": { "text/*": {} } }, "4XX": { "description": "" } }
    });
    let app = Router::new().route("/{id}", get(handler));
    let report = run(document("/{id}", operation), app).await;
    report.assert_ok();
    assert!(report.never_succeeded().is_empty(), "{report}");
}

#[tokio::test]
async fn forms_are_supported() {
    #[derive(Deserialize)]
    struct Login {
        user: String,
        attempts: u8,
    }
    let operation = json!({
        "requestBody": { "required": true, "content": { "application/x-www-form-urlencoded": {
            "schema": {
                "type": "object", "required": ["user", "attempts"],
                "properties": {
                    "user": { "type": "string", "pattern": "^[a-z]{3,8}\\d$" },
                    "attempts": { "type": "integer", "minimum": 0, "maximum": 9 }
                }
            }
        }}},
        "responses": { "200": { "description": "" } }
    });
    let app = Router::new().route(
        "/",
        post(async |Form(login): Form<Login>| {
            assert!(
                (4..=9).contains(&login.user.len()) && login.attempts < 10,
                "{}",
                login.user
            );
        }),
    );
    run(document("/", operation), app).await.assert_ok();
}

#[tokio::test]
async fn what_cannot_be_tested_is_listed() {
    let mut document = users();
    let upload = json!({
        "requestBody": { "required": true, "content": { "multipart/form-data": {} } },
        "responses": {}
    });
    let impossible = json!({
        "requestBody": json_body(&json!({ "type": "integer", "minimum": 5, "maximum": 1 })),
        "responses": {}
    });
    document["paths"]["/files"] = json!({ "post": upload });
    document["paths"]["/never"] = json!({ "post": impossible });
    let app = Router::new().route("/users", post(create).get(list));
    let gauntlet = Gauntlet::new(document).unwrap().skip("GET /users");
    let report = gauntlet.run(app).await;
    let mut skipped: Vec<_> = report
        .skipped()
        .iter()
        .map(|s| (s.operation(), s.reason()))
        .collect();
    skipped.sort_unstable();
    assert_eq!(
        skipped,
        [
            ("GET /users", "as requested"),
            ("POST /files", "the body is multipart/form-data"),
            ("POST /never", "cannot generate the body"),
        ]
    );
}

#[tokio::test]
#[should_panic(expected = "no operation could be tested")]
async fn testing_nothing_is_not_a_success() {
    run(json!({ "openapi": "3.1.0", "paths": {} }), Router::new())
        .await
        .assert_ok();
}

#[tokio::test]
async fn given_values_and_headers_are_used_and_secrets_hidden() {
    let operation = json!({
        "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }],
        "responses": { "200": { "description": "" }, "404": { "description": "" } }
    });
    let app = || {
        Router::new().route(
            "/api/{id}",
            get(async |Path(id): Path<String>, h: HeaderMap| {
                match (id.as_str(), h.contains_key("authorization")) {
                    ("known", true) => StatusCode::NO_CONTENT,
                    _ => StatusCode::NOT_FOUND,
                }
            }),
        )
    };
    let gauntlet = || {
        Gauntlet::new(document("/{id}", operation.clone()))
            .unwrap()
            .base_path("/api")
    };
    let report = gauntlet().run(app()).await;
    assert_eq!(report.never_succeeded(), ["GET /{id}"]);

    let secret = HeaderValue::from_static("Bearer hunter2");
    let gauntlet = gauntlet()
        .parameter("id", "known")
        .header(HeaderName::from_static("authorization"), secret);
    let report = gauntlet.run(app()).await;
    assert_eq!(problems(&report), [&Problem::UndocumentedStatus]);
    let text = report.to_string();
    assert!(
        text.contains("204 No Content") && !text.contains("hunter2"),
        "{text}"
    );
}

#[tokio::test]
async fn the_same_seed_sends_the_same_requests() {
    let text = async |seed| {
        let app = Router::new().route("/users", post(async || "?").get(async || "?"));
        Gauntlet::new(users())
            .unwrap()
            .seed(seed)
            .run(app)
            .await
            .to_string()
    };
    assert_eq!(text(1).await, text(1).await);
    assert_ne!(text(1).await, text(2).await);
}

#[test]
fn unusable_documents_are_rejected() {
    let new = |document| Gauntlet::new(document).unwrap_err();
    assert_eq!(
        new(json!({ "swagger": "2.0" })),
        Error::Version(String::new())
    );
    let schema = |schema: Value| document("/", json!({ "requestBody": json_body(&schema) }));
    let missing = new(document(
        "/",
        json!({ "requestBody": { "$ref": "#/components/x" } }),
    ));
    assert_eq!(missing, Error::Reference("#/components/x".into()));
    assert!(matches!(
        new(schema(json!({ "type": 5 }))),
        Error::Schema { .. }
    ));
    let nowhere = schema(json!({ "$ref": "#/components/schemas/Nope" }));
    assert!(matches!(new(nowhere), Error::Schema { .. }));
    let circular = json!({ "openapi": "3.1.0", "paths": { "/": { "$ref": "#/paths/~1" } } });
    assert!(matches!(new(circular), Error::Reference(_)));
}

/// Schemas that nest, combine and restrict in different ways.
fn schema() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(json!({ "type": "boolean" })),
        Just(json!({ "type": ["string", "null"], "maxLength": 3 })),
        Just(json!({ "enum": ["a", 1, null] })),
        Just(json!({ "const": { "a": 1 } })),
        Just(json!({ "$ref": "#/components/schemas/Tree" })),
        (-50_i64..50, 0_i64..50)
            .prop_map(|(a, n)| json!({ "type": "integer", "minimum": a, "maximum": a + n })),
        (1_i64..9).prop_map(|n| json!({ "type": "integer", "multipleOf": n, "format": "int64" })),
        (0_i64..9).prop_map(|n| json!({ "type": "number", "exclusiveMinimum": n })),
        prop::sample::select(vec![
            "date",
            "date-time",
            "time",
            "uuid",
            "email",
            "ipv4",
            "ipv6",
            "uri",
            "hostname",
            "duration"
        ])
        .prop_map(|f| json!({ "type": "string", "format": f })),
        prop::sample::select(vec![
            "^[A-Z]{3}-\\d{2,4}$",
            "a|b+",
            "^\\w+@\\w+\\.com$",
            "[^a-z]",
            "^$"
        ])
        .prop_map(|p| json!({ "type": "string", "pattern": p })),
    ];
    leaf.prop_recursive(3, 20, 3, |inner| {
        prop_oneof![
            (inner.clone(), 0..3).prop_map(|(s, n)| json!({ "type": "array", "items": s, "minItems": n })),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| json!({
                "type": "object", "properties": { "a": a, "b": b }, "required": ["a"], "additionalProperties": false
            })),
            inner.clone().prop_map(|s| json!({ "additionalProperties": s, "minProperties": 1 })),
            (inner.clone(), inner.clone()).prop_map(|(a, b)| json!({ "anyOf": [a, b] })),
            (inner.clone(), inner).prop_map(|(a, b)| json!({ "allOf": [
                { "type": "object", "properties": { "a": a }, "required": ["a"] },
                { "type": "object", "properties": { "b": b } }
            ]})),
        ]
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn generated_bodies_are_as_valid_as_they_claim(schema in schema(), seed: u64) {
        let mut document = document("/", json!({
            "requestBody": json_body(&schema),
            "responses": { "200": { "description": "" }, "400": { "description": "" } }
        }));
        let tree = json!({ "type": "object", "required": ["next"], "properties": {
            "next": { "anyOf": [{ "type": "null" }, { "$ref": "#/components/schemas/Tree" }] }
        }});
        document["components"] = json!({ "schemas": { "Tree": tree } });
        // Judges the requests with an independent validator.
        let mut root = json!({ "components": document["components"], "allOf": [schema] });
        root["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
        let validator = jsonschema::options().should_validate_formats(true).build(&root).unwrap();
        let validator = std::sync::Arc::new(validator);
        let app = Router::new().route("/", post(async move |body: String| {
            match serde_json::from_str(&body) {
                Ok(value) if validator.is_valid(&value) => StatusCode::OK,
                _ => StatusCode::BAD_REQUEST,
            }
        }));
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let gauntlet = Gauntlet::new(document).unwrap().seed(seed).cases(10);
        let report = runtime.block_on(gauntlet.run(app));
        prop_assert!(report.is_ok() && report.skipped().is_empty(), "{report}");
        prop_assert!(report.never_succeeded().is_empty(), "{report}");
    }
}
