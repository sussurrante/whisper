# spec/

The Specification and everything the Conformance suite reads: prose, JSON Schemas, `registry.json`, Conformance cases, fixtures, goldens ([ADR 0008](../docs/adr/0008-declarative-conformance-shared-comparator.md)).

- `registry.json` here is the source of truth for the Model registry. Never edit a copy of it elsewhere; packages receive generated copies.
- Never hand-edit a golden. Goldens come only from the core reference driver, per target and Native core version, and are immutable once that core version is released.
- A Conformance case is declarative data, not code. Use the glossary's terms (Conformance case, Golden, Tolerance class, Drift report).
- Change `registry.json` only by editing `registry-generate.sh` and rerunning it. After a change run `cargo xtask registry sync`; `cargo xtask registry check` (also in CI) fails on a drifted copy.
- Regenerate goldens only with `cargo xtask conformance core --bless`, and generated fixtures with `cargo xtask conformance fixtures`; `cargo xtask spec check` validates cases, goldens and `FIXTURES.md`.
