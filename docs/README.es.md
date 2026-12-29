# openapi-gauntlet

[English](../README.md) · **Español** · [Português](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![crates.io downloads](https://img.shields.io/crates/d/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![docs.rs](https://img.shields.io/docsrs/openapi-gauntlet?style=social&logo=docsdotrs)](https://docs.rs/openapi-gauntlet)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/openapi-gauntlet/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/openapi-gauntlet/actions/workflows/ci.yml)

Comprueba que un router de [axum](https://crates.io/crates/axum), o cualquier
otro servicio de [tower](https://crates.io/crates/tower), haga lo que dice su
documento OpenAPI.

`openapi-gauntlet` genera peticiones a partir del documento, las envía a tu
servicio dentro de una prueba normal, sin red ni puerto, y compara las respuestas
con lo documentado.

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

Si algo está mal, la prueba falla con la petición más corta que lo demuestra:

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

## Qué se revisa

La mitad de las peticiones son válidas. La otra mitad tiene un error, como un
parámetro faltante, un valor de otro tipo o un cuerpo truncado. Para todas ellas:

- el servicio no entra en pánico ni responde con un estado 5xx;
- el estado y el tipo de contenido están documentados;
- el cuerpo cumple con su esquema, incluidos formatos como `date-time`.

Además, las peticiones con un error tienen que rechazarse con un estado 4xx.

## Opciones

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

La misma semilla siempre envía las mismas peticiones, así que las fallas no
aparecen y desaparecen.

Con [utoipa](https://crates.io/crates/utoipa), pasa
`serde_json::to_value(ApiDoc::openapi())?` como el documento.

## Limitaciones

- Solo OpenAPI 3.0 y 3.1, en un único documento. Convierte primero el YAML a JSON.
- Los cuerpos de las peticiones pueden ser JSON, formularios y texto. Las
  operaciones que necesitan otra cosa, como la carga de archivos, aparecen como
  omitidas.
- Los encabezados de respuesta, los links y los callbacks no se revisan.
- Las peticiones no se basan unas en otras. Si una operación solo tiene éxito con
  un identificador que existe, proporciónalo con `parameter`. El reporte enumera
  las operaciones que nunca tuvieron éxito.
- El servicio cambia su estado como de costumbre, así que usa una base de datos
  de pruebas.

Para pruebas a través de la red, o de servicios en otros lenguajes, consulta
[Schemathesis](https://schemathesis.io), que inspiró esta biblioteca.

## Versión mínima de Rust

Rust 1.88.

## Cómo contribuir

Los reportes de errores, las ideas y los pull requests son bienvenidos. Primero
lee [CONTRIBUTING.md](../CONTRIBUTING.md), y usa
[Discussions](https://github.com/fernandodilland/openapi-gauntlet/discussions) para las preguntas.

## Licencia

[openapi-gauntlet](https://github.com/fernandodilland/openapi-gauntlet) se publica bajo la [licencia MIT](../LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
