# openapi-gauntlet

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · [Français](README.fr.md) · **Deutsch** · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![crates.io downloads](https://img.shields.io/crates/d/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![docs.rs](https://img.shields.io/docsrs/openapi-gauntlet?style=social&logo=docsdotrs)](https://docs.rs/openapi-gauntlet)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/openapi-gauntlet/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/openapi-gauntlet/actions/workflows/ci.yml)

Prüfe, ob ein [axum](https://crates.io/crates/axum)-Router oder ein beliebiger
anderer [tower](https://crates.io/crates/tower)-Service tut, was sein
OpenAPI-Dokument sagt.

`openapi-gauntlet` erzeugt Requests aus dem Dokument, schickt sie innerhalb eines
normalen Tests an deinen Dienst, ohne Netzwerk oder Port, und vergleicht die
Responses mit dem, was dokumentiert ist.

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

Wenn etwas nicht stimmt, schlägt der Test mit dem kürzesten Request fehl, der es
zeigt:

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

## Was geprüft wird

Die Hälfte der Requests ist gültig. Die andere Hälfte hat einen Fehler, etwa
einen fehlenden Parameter, einen Wert eines anderen Typs oder einen
abgeschnittenen Body. Für alle gilt:

- der Dienst gerät weder in Panik noch antwortet er mit einem 5xx-Status;
- der Status und der Content-Type sind dokumentiert;
- der Body entspricht seinem Schema, einschließlich Formaten wie `date-time`.

Außerdem müssen Requests mit einem Fehler mit einem 4xx-Status abgelehnt werden.

## Optionen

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

Derselbe Seed schickt immer dieselben Requests, sodass Fehler nicht mal auftreten
und mal nicht.

Mit [utoipa](https://crates.io/crates/utoipa) übergibst du
`serde_json::to_value(ApiDoc::openapi())?` als Dokument.

## Einschränkungen

- Nur OpenAPI 3.0 und 3.1, in einem einzigen Dokument. Konvertiere YAML zuerst
  nach JSON.
- Request-Bodys können JSON, Formulare und Text sein. Operationen, die etwas
  anderes brauchen, etwa Datei-Uploads, werden als übersprungen aufgeführt.
- Response-Header, Links und Callbacks werden nicht geprüft.
- Requests bauen nicht aufeinander auf. Wenn eine Operation nur mit einem
  existierenden Bezeichner gelingt, gib ihn mit `parameter` an. Der Bericht
  listet die Operationen auf, die nie erfolgreich waren.
- Der Dienst ändert seinen Zustand wie gewohnt, verwende also eine
  Testdatenbank.

Für Tests über das Netzwerk oder von Diensten in anderen Sprachen siehe
[Schemathesis](https://schemathesis.io), das dieses Crate inspiriert hat.

## Minimal unterstützte Rust-Version

Rust 1.88.

## Mitwirken

Fehlerberichte, Ideen und Pull Requests sind willkommen. Lies zuerst
[CONTRIBUTING.md](../CONTRIBUTING.md) und nutze die
[Discussions](https://github.com/fernandodilland/openapi-gauntlet/discussions)
für Fragen.

## Lizenz

[openapi-gauntlet](https://github.com/fernandodilland/openapi-gauntlet) wird
unter der [MIT-Lizenz](../LICENSE) veröffentlicht.
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
