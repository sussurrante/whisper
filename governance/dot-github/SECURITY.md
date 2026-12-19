# Security policy

This policy covers every repository in the `sussurrante` organisation: the monorepo [`sussurrante/whisper`](https://github.com/sussurrante/whisper) and its read-only split repos (`whisper-php`, `whisper-laravel`).

## Reporting a vulnerability

Use **private vulnerability reporting**: [report a vulnerability](https://github.com/sussurrante/whisper/security/advisories/new) on the monorepo. Please don't open a public issue or PR for a suspected vulnerability.

The split repos have issues disabled and take no PRs; report there through the same link.

## What we acknowledge within 7 days

The maintainer is one person, so the promise is best effort: an acknowledgement **within 7 days**. There is no SLA beyond that.

## Scope

In scope:

- the decode path of the Native core;
- download, verification and unpacking of the Native core and of models (hash pinning, path traversal);
- how the process adapter builds its arguments;
- cache permissions.

Out of scope:

- what the model writes;
- memory and duration exhaustion (spec 1.0 sets no limits, and says so in the docs);
- engine (whisper.cpp) bugs: we report those upstream and ship a core patch.

## Supported versions

The latest minor of each language package, plus the Native core version it pins. Older minors don't get fixes.

## How fixes ship

A fix ships as a Native core patch plus a patch of each language package that updates the pinned hash. Advisories are published as GitHub Security Advisories (GHSA), and through RustSec for the Rust crate.
