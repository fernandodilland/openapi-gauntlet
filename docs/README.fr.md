# openapi-gauntlet

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · **Français** · [Deutsch](README.de.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![crates.io downloads](https://img.shields.io/crates/d/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![docs.rs](https://img.shields.io/docsrs/openapi-gauntlet?style=social&logo=docsdotrs)](https://docs.rs/openapi-gauntlet)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/openapi-gauntlet/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/openapi-gauntlet/actions/workflows/ci.yml)

Vérifiez qu'un routeur [axum](https://crates.io/crates/axum), ou tout autre
service [tower](https://crates.io/crates/tower), fait ce que dit son document
OpenAPI.

`openapi-gauntlet` génère des requêtes à partir du document, les envoie à votre
service au sein d'un test ordinaire, sans réseau ni port, et compare les réponses
avec ce qui est documenté.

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

Si quelque chose ne va pas, le test échoue en affichant la requête la plus courte
qui le montre :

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

## Ce qui est vérifié

La moitié des requêtes sont valides. L'autre moitié contiennent une erreur, par
exemple un paramètre manquant, une valeur d'un autre type ou un corps tronqué.
Pour toutes ces requêtes :

- le service ne panique pas et ne répond pas avec un statut 5xx ;
- le statut et le type de contenu sont documentés ;
- le corps respecte son schéma, y compris les formats tels que `date-time`.

De plus, les requêtes contenant une erreur doivent être rejetées avec un statut
4xx.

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

Une même graine envoie toujours les mêmes requêtes, de sorte que les échecs ne
vont et viennent pas.

Avec [utoipa](https://crates.io/crates/utoipa), passez
`serde_json::to_value(ApiDoc::openapi())?` comme document.

## Limites

- Uniquement OpenAPI 3.0 et 3.1, dans un seul document. Convertissez d'abord le
  YAML en JSON.
- Les corps de requête peuvent être du JSON, des formulaires et du texte. Les
  opérations qui nécessitent autre chose, comme des envois de fichiers, sont
  listées comme ignorées.
- Les en-têtes de réponse, les liens et les callbacks ne sont pas vérifiés.
- Les requêtes ne s'appuient pas les unes sur les autres. Si une opération ne
  réussit qu'avec un identifiant existant, fournissez-le avec `parameter`. Le
  rapport liste les opérations qui n'ont jamais réussi.
- Le service modifie son état comme d'habitude : utilisez donc une base de
  données de test.

Pour des tests à travers le réseau, ou de services écrits dans d'autres langages,
consultez [Schemathesis](https://schemathesis.io), qui a inspiré cette crate.

## Version minimale de Rust prise en charge

Rust 1.88.

## Contribuer

Les signalements de bugs, les idées et les pull requests sont les bienvenus.
Lisez d'abord [CONTRIBUTING.md](../CONTRIBUTING.md), et utilisez les
[Discussions](https://github.com/fernandodilland/openapi-gauntlet/discussions)
pour vos questions.

## Licence

[openapi-gauntlet](https://github.com/fernandodilland/openapi-gauntlet) est
distribué sous la [licence MIT](../LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
