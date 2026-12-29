# openapi-gauntlet

[English](../README.md) · [Español](README.es.md) · [Português](README.pt-BR.md) · [Français](README.fr.md) · [Deutsch](README.de.md) · [日本語](README.ja.md) · **简体中文**

[![Software License](https://img.shields.io/badge/license-MIT-brightgreen.svg?style=social)](../LICENSE)
[![crates.io version](https://img.shields.io/crates/v/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![crates.io downloads](https://img.shields.io/crates/d/openapi-gauntlet?style=social&logo=rust)](https://crates.io/crates/openapi-gauntlet)
[![docs.rs](https://img.shields.io/docsrs/openapi-gauntlet?style=social&logo=docsdotrs)](https://docs.rs/openapi-gauntlet)
[![CI](https://img.shields.io/github/actions/workflow/status/fernandodilland/openapi-gauntlet/ci.yml?style=social&logo=githubactions&label=CI)](https://github.com/fernandodilland/openapi-gauntlet/actions/workflows/ci.yml)

检查一个 [axum](https://crates.io/crates/axum) 路由器或任何其他 [tower](https://crates.io/crates/tower) 服务的实际行为是否与它的 OpenAPI 文档一致。

`openapi-gauntlet` 根据文档生成请求，在普通测试中把它们发给你的服务（无需网络或端口），然后将响应与文档中的描述进行比较。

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

如果有问题，测试会失败，并给出能复现问题的最短请求：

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

## 检查哪些内容

一半请求是有效的。另一半各带一处错误，例如缺少参数、值的类型不对或请求体被截断。对所有请求：

- 服务既不 panic，也不返回 5xx 状态码；
- 状态码和内容类型在文档中有记载；
- 响应体符合其 schema，包括 `date-time` 等格式。

此外，带错误的请求必须以 4xx 状态码拒绝。

## 选项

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

相同的种子总是发送相同的请求，因此失败不会时有时无。

如果使用 [utoipa](https://crates.io/crates/utoipa)，请传入 `serde_json::to_value(ApiDoc::openapi())?` 作为文档。

## 局限

- 仅支持 OpenAPI 3.0 和 3.1，且必须是单个文档。YAML 需要先转换为 JSON。
- 请求体可以是 JSON、表单和文本。需要其他内容（例如文件上传）的操作会列为已跳过。
- 不检查响应头、links 和回调。
- 请求之间没有前后依赖。如果某个操作只有使用已存在的标识符才能成功，请用 `parameter` 提供它。报告会列出从未成功过的操作。
- 服务会像平常一样改变自身状态，因此请使用测试数据库。

如果要通过网络测试，或测试用其他语言编写的服务，请参见 [Schemathesis](https://schemathesis.io)，本 crate 的灵感即来源于它。

## 最低支持的 Rust 版本

Rust 1.88。

## 参与贡献

欢迎提交 bug 报告、想法和 pull request。请先阅读 [CONTRIBUTING.md](../CONTRIBUTING.md)，有问题请到 [Discussions](https://github.com/fernandodilland/openapi-gauntlet/discussions) 提问。

## 许可证

[openapi-gauntlet](https://github.com/fernandodilland/openapi-gauntlet) 基于 [MIT 许可证](../LICENSE)发布。Copyright (c) 2026 [Fernando Dilland](https://github.com/fernandodilland)。
