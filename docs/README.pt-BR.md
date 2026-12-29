# openapi-gauntlet

[English](../README.md) · [Español](README.es.md) · **Português** · [Français](README.fr.md) · [Deutsch](README.de.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![crates.io downloads](https://img.shields.io/crates/d/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![docs.rs](https://img.shields.io/docsrs/openapi-gauntlet?style=social&logo=docsdotrs)](https://docs.rs/openapi-gauntlet)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/openapi-gauntlet/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/openapi-gauntlet/actions/workflows/ci.yml)

Verifique se um router [axum](https://crates.io/crates/axum), ou qualquer outro
serviço [tower](https://crates.io/crates/tower), faz o que o documento OpenAPI
dele diz.

O `openapi-gauntlet` gera requisições a partir do documento, envia-as ao seu
serviço dentro de um teste normal, sem rede nem porta, e compara as respostas
com o que está documentado.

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

Se algo estiver errado, o teste falha com a requisição mais curta que mostra o
problema:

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

## O que é verificado

Metade das requisições é válida. A outra metade tem um erro, como um parâmetro
ausente, um valor de outro tipo ou um corpo truncado. Para todas elas:

- o serviço não entra em pânico nem responde com um status 5xx;
- o status e o content type estão documentados;
- o corpo corresponde ao seu schema, incluindo formatos como `date-time`.

Além disso, as requisições com um erro precisam ser rejeitadas com um status
4xx.

## Opções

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

A mesma seed sempre envia as mesmas requisições, então as falhas não aparecem e
desaparecem.

Com o [utoipa](https://crates.io/crates/utoipa), passe
`serde_json::to_value(ApiDoc::openapi())?` como documento.

## Limitações

- Somente OpenAPI 3.0 e 3.1, em um único documento. Converta YAML para JSON
  antes.
- Os corpos de requisição podem ser JSON, formulários e texto. Operações que
  precisam de qualquer outra coisa, como upload de arquivos, são listadas como
  ignoradas.
- Cabeçalhos de resposta, links e callbacks não são verificados.
- As requisições não se baseiam umas nas outras. Se uma operação só tiver
  sucesso com um identificador que existe, forneça-o com `parameter`. O
  relatório lista as operações que nunca tiveram sucesso.
- O serviço altera seu estado como de costume, então use um banco de dados de
  teste.

Para testes pela rede, ou de serviços em outras linguagens, veja o
[Schemathesis](https://schemathesis.io), que inspirou este crate.

## Versão mínima de Rust suportada

Rust 1.88.

## Como contribuir

Relatos de bugs, ideias e pull requests são bem-vindos. Leia primeiro o
[CONTRIBUTING.md](../CONTRIBUTING.md) e use as
[Discussions](https://github.com/fernandodilland/openapi-gauntlet/discussions)
para perguntas.

## Licença

O [openapi-gauntlet](https://github.com/fernandodilland/openapi-gauntlet) é
distribuído sob a [licença MIT](../LICENSE).
Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
