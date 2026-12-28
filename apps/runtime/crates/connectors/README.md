# althar-connectors

How Althar talks to code hosts and trackers, in Rust: what `packages/connectors` is to the TypeScript runtime ([the plan](../../../../docs/plans/native/runtime.md), the crate table). One model of a code host and one of a tracker, and an adapter for each product.

| Module | What it holds | From |
| --- | --- | --- |
| `model` | `CodeHost`, `Tracker`, what each can do, and what they give and take | `model/model.ts` |
| `products` | Every product: where it is, how a person signs in to it; and the links, remotes and servers it is known by | `products/` |
| `http` | A call to a service: signed in, bounded in time and size, its answer checked against a shape and its failure classified | `http/http.ts`, `http/errors.ts` |
| `web` | The network itself: the proxy, the certificates, and where a redirect may take what a request carries | what `fetch` does for the TypeScript |
| `credentials` | What signs Althar in, and signing in with a browser | `credentials/` |
| `checks` | How a check asks what a connection may do | `checks/` |
| `code_hosts` | An adapter for each code host (`github`, `gitlab`, `bitbucket`), and what several share: releases, mentions, posting a review a comment at a time, bringing a branch up to date in a copy | `codeHosts/` |
| `trackers` | An adapter for each tracker that is one alone (`linear`, `jira`, `trello`, `clickup`), and Linear's uploads and other resources; and the tables of what each finds and changes | `trackers/` |
| `service_api` | A call past the model, as an agent writes one | `serviceApi/` |
| `testing` | A code host and tracker in memory, which a test acts on as other people, behind the feature `testing` | `testing/` |
| `shape`, `json`, `dates` | An answer read as Effect's schemas read it, and JSON and dates as JavaScript writes them | |

## A credential goes to its service and nowhere else

A token is a `Secret` from where it is read to where it is sent, and a `Secret` prints as nothing. A `Request` keeps it apart from its other headers, so nothing that goes over the headers sends it on; a request printed is its method, its address without the query and its headers' names. A failure's words are the service's or Althar's own.

`Web` follows redirects itself. What signs a request in, and the service's own headers, go on only to the same scheme, host and port, or to `https:` where it was `http:`. A request that would take its body to another place isn't sent on. A sign-in's form, which carries a refresh token or a code, is sent on nowhere. The TypeScript leaves these to `fetch`, whose rules are its host's.

`tests/connectors/web.rs` and `limits.rs` hold each of these.

## Held to the TypeScript

`packages/connectors/tests/held.ts` keeps what the TypeScript's own tests make an adapter do: a call and its input, every request it sent with what it was answered, and what it said. `tests/connectors/replay.rs` plays the same answers to the Rust, which must send the same requests, in the same order and at the same time, and say the same. No service is asked anything. The fake is held the same way, with what a test does on it as other people and reads of it (`tests/connectors/fakes.rs`).

The models' contracts, which every host and tracker keeps, are data both languages run (`packages/connectors/tests/contract.json`): here on the fake, and on every adapter, answered as a small service of its product answered the TypeScript's (`tests/connectors/contract.rs`).

After a change to the TypeScript, in `packages/connectors`:

```sh
ALTHAR_WRITE_VECTORS=1 bunx vitest run --maxWorkers=1
```

## Checks

From the repository root:

```sh
cargo test -p althar-connectors
cargo clippy -p althar-connectors --all-targets -- -D warnings
cargo fmt -p althar-connectors -- --check
```
