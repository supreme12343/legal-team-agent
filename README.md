# Legal Team Agent

Contract scanner with three roles: summarizer (parties/term/fees), reviewer (clause segmentation), risk (12 rule categories: liability, indemnity, auto-renew, termination, jurisdiction, unilateral change, non-compete, …) with severity, evidence snippets, advice, and an aggregate risk score. Not legal advice.

Std-only Rust (edition 2021), no external crates, no network, no API keys.
Deterministic offline mock-AI logic: the agent roles are rule-based
stand-ins behind the same interfaces a real LLM backend would use.

## Run

```sh
export PATH="$HOME/.cargo/bin:$PATH"
cargo run              # built-in sample contract
cargo run -- contract.txt
cargo test
```

## Design

Headings (`1. Term`, `Section 4`, ALL-CAPS) segment clauses; a static `RULES` table of patterns/severity/advice is matched per clause; score = Σ severity points (LOW 1 / MED 3 / HIGH 7).

## Plugging in a real LLM later

Keep the pipeline/roles and data types; replace the deterministic core:
swap the planner/scorer/rule functions for calls to a chat-completions
endpoint (prompt = role instructions + the same structured input, parse
JSON back into the same structs), add an HTTP client crate (e.g. `ureq`)
and read the API key from an environment variable. The CLI, rendering,
and tests around parsing/scoring stay unchanged; add a `--mock` flag to
keep the offline behaviour for tests and demos.

## License

AGPL-3.0-only. See [../LICENSE](../LICENSE).

## UI

Agent Console (Raylight design, same for all 20 tools): `cargo run --bin ui -- 7878`, then open http://127.0.0.1:7878 — see [UI.md](UI.md).
