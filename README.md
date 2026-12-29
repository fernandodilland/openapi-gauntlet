# openapi-gauntlet

**English** · [Español](docs/README.es.md) · [Português](docs/README.pt-BR.md) · [Français](docs/README.fr.md) · [Deutsch](docs/README.de.md) · [日本語](docs/README.ja.md) · [简体中文](docs/README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](LICENSE)
[![crates.io version](https://img.shields.io/crates/v/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![crates.io downloads](https://img.shields.io/crates/d/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![docs.rs](https://img.shields.io/docsrs/openapi-gauntlet?style=social&logo=docsdotrs)](https://docs.rs/openapi-gauntlet)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/openapi-gauntlet/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/openapi-gauntlet/actions/workflows/ci.yml)

Check that an [axum](https://crates.io/crates/axum) router, or any other
[tower](https://crates.io/crates/tower) service, does what its OpenAPI document
says.

`openapi-gauntlet` generates requests from the document, sends them to your
service inside a normal test, without a network or a port, and compares the
responses with what is documented.

```sh
cargo add --dev openapi-gauntlet
```

```rust,no_run
use openapi_gauntlet::Gauntlet;

fn app() -> axum::Router {
    axum::Router::new() // your routes
}

#[tokio::test]
async fn the_api_matches_its_document() {
    let document = serde_json::from_str(include_str!("openapi.json")).unwrap();

    Gauntlet::new(document).unwrap().run(app()).await.assert_ok();
}
```

If something is wrong, the test fails with the shortest request that shows it:

```text
1. GET /squares/{n}: the service panicked: attempt to multiply with overflow
   > GET /squares/2147483647

2. POST /users: an invalid request was not rejected: /email is "not valid"
   > POST /users
   > content-type: application/json
   > {"email":"not valid"}
   < 200 OK

200 requests, 2 problems, seed 0
```

## What is checked

Half of the requests are valid. The other half have one mistake, such as a
missing parameter, a value of another type or a truncated body. For all of them:

- the service neither panics nor answers with a 5xx status;
- the status and the content type are documented;
- the body matches its schema, including formats such as `date-time`.

In addition, requests with a mistake have to be rejected with a 4xx status.

## Options

```rust
use http::{HeaderValue, header::AUTHORIZATION};
use openapi_gauntlet::{Error, Gauntlet};

fn gauntlet(document: serde_json::Value) -> Result<Gauntlet, Error> {
    Ok(Gauntlet::new(document)?
        .header(AUTHORIZATION, HeaderValue::from_static("Bearer test"))
        .parameter("user_id", "1")      // something that exists
        .skip("DELETE /users/{user_id}")
        .allow_status(422)              // even if it is not documented
        .cases(200)
        .seed(7))
}
```

The same seed always sends the same requests, so failures do not come and go.

With [utoipa](https://crates.io/crates/utoipa), pass
`serde_json::to_value(ApiDoc::openapi())?` as the document.

## Limitations

- Only OpenAPI 3.0 and 3.1, in one document. Convert YAML to JSON first.
- Request bodies can be JSON, forms and text. Operations that need anything else,
  such as file uploads, are listed as skipped.
- Response headers, links and callbacks are not checked.
- Requests do not build on each other. If an operation only succeeds with an
  identifier that exists, provide it with `parameter`. The report lists the
  operations that never succeeded.
- The service changes its state as usual, so use a test database.

For tests over the network, or of services in other languages, see
[Schemathesis](https://schemathesis.io), which inspired this crate.

## Minimum supported Rust version

Rust 1.88.

## Contributing

Bug reports, ideas and pull requests are welcome. Read
[CONTRIBUTING.md](CONTRIBUTING.md) first, and use
[Discussions](https://github.com/fernandodilland/openapi-gauntlet/discussions) for questions.

## License

[openapi-gauntlet](https://github.com/fernandodilland/openapi-gauntlet) is released under the [MIT license](LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
