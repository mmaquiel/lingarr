# f1-types review
Verdict: changes-required
CI: pass (no ./ci.sh exists; cargo fmt --check, cargo clippy -p lingarr-types --all-targets -- -D warnings, cargo test -p lingarr-types [85 tests], and cargo build -p lingarr-types --target wasm32-unknown-unknown passed)

## Findings
- [blocking] crates/types/src/auth.rs:7 — Request deserialization is not case-insensitive: camelCase names plus PascalCase aliases accept only those exact spellings. This affects the request structs throughout the crate; support case-insensitive field matching and add regression tests for other casing. Spec: docs/specs/README.md §Conventions ("Request parsing is case-insensitive"). Failure scenario: login body `{"USERNAME":"admin","PASSWORD":"secret"}` fails with `missing field username`; Q22 action body `{"ID":42}` fails with `missing field id`; deserializing `{"pagesize":5,"ascending":false}` as ListQuery silently uses pageSize 20 instead of 5.
