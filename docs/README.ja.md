# openapi-gauntlet

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · **日本語** · [简体中文](README.zh-CN.md)

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![crates.io downloads](https://img.shields.io/crates/d/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![docs.rs](https://img.shields.io/docsrs/openapi-gauntlet?style=social&logo=docsdotrs)](https://docs.rs/openapi-gauntlet)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/openapi-gauntlet/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/openapi-gauntlet/actions/workflows/ci.yml)

[axum](https://crates.io/crates/axum) のルーターや、その他の [tower](https://crates.io/crates/tower) サービスが、OpenAPI ドキュメントの記述どおりに動作するかを検査します。

`openapi-gauntlet` はドキュメントからリクエストを生成し、通常のテストの中で、ネットワークもポートも使わずにサービスへ送信して、レスポンスをドキュメントの記述と比較します。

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

問題がある場合、テストは失敗し、その問題を再現する最も短いリクエストを表示します。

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

## 検査内容

リクエストの半分は正しいものです。残りの半分には、パラメーターの欠落、異なる型の値、途中で切れたボディなどの誤りが 1 つ含まれます。すべてのリクエストについて、次のことを検査します。

- サービスがパニックを起こさず、5xx ステータスも返さないこと。
- ステータスとコンテンツタイプがドキュメントに記載されていること。
- ボディがスキーマに適合すること。`date-time` などのフォーマットも含みます。

さらに、誤りのあるリクエストは、4xx ステータスで拒否される必要があります。

## オプション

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

同じシードからは常に同じリクエストが送信されるため、失敗が出たり消えたりすることはありません。

[utoipa](https://crates.io/crates/utoipa) を使う場合は、ドキュメントとして `serde_json::to_value(ApiDoc::openapi())?` を渡してください。

## 制限事項

- 対応するのは、1 つのドキュメントにまとまった OpenAPI 3.0 と 3.1 だけです。YAML は事前に JSON へ変換してください。
- リクエストボディに使えるのは、JSON、フォーム、テキストです。ファイルアップロードなど、それ以外を必要とするオペレーションは、スキップしたものとして一覧に表示します。
- レスポンスヘッダー、リンク、コールバックは検査しません。
- リクエストは、前のリクエストの結果を引き継ぎません。存在する識別子を指定しないと成功しないオペレーションには、`parameter` で識別子を指定してください。一度も成功しなかったオペレーションは、レポートに一覧表示されます。
- サービスの状態は通常どおり変化するため、テスト用のデータベースを使ってください。

ネットワーク経由のテストや、他の言語で書かれたサービスのテストには、このクレートの着想元である [Schemathesis](https://schemathesis.io) を参照してください。

## サポートする最小の Rust バージョン

Rust 1.88 です。

## コントリビューション

バグ報告、アイデア、プルリクエストを歓迎します。まず [CONTRIBUTING.md](../CONTRIBUTING.md) をお読みください。質問には [Discussions](https://github.com/fernandodilland/openapi-gauntlet/discussions) をご利用ください。

## ライセンス

[openapi-gauntlet](https://github.com/fernandodilland/openapi-gauntlet) は [MIT ライセンス](../LICENSE)の下で公開されています。Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland).
