---
status: accepted (2026-12-19, ticket 27)
---

# AI-assisted contributions are accepted with accountability, and the maintainer's own AI use is disclosed once, at project level

This project is maintained by one person with heavy AI assistance. Its two upstreams restrict AI-generated contributions: whisper.cpp rejects predominantly AI-generated PRs and AI-written PR text, and Laravel closes PRs with AI-generated descriptions. whisper-rs refuses any GenAI-assisted contribution. Copying those rules for incoming contributions would hold contributors to a standard the maintainer doesn't meet. So we accept AI-assisted contributions with accountability:
- The contributor must have reviewed, tested and understood every line, and must be able to explain it in review.
- The PR template asks contributors to disclose substantial AI use.
- PR descriptions may be AI-assisted, but they must be accurate.
- PRs opened by unattended agents, and mass-opened PRs, are closed without review.

The maintainer's own AI use is disclosed once, in the README and `CONTRIBUTING.md` ("maintained by one person with heavy AI assistance; every change is reviewed by the maintainer"), not with a trailer on every commit. Contributions are inbound = outbound under MIT, with no DCO and no CLA.

Going outward, ADR 0001 still applies: anything posted to an upstream is written by the maintainer personally. Agents working in this repo never post to third-party trackers or repos. They draft the text into a file, and the maintainer rewrites and posts it.

## Considered options

- **Upstream's rule (reject predominantly AI-generated PRs, require human-written descriptions):** consistent with whisper.cpp and Laravel, but hypocritical for this project, and it would turn away the contributors most like the maintainer.
- **No rules:** invites the unreviewed mass PRs that a solo maintainer can't triage.
- **An `Assisted-by:` trailer on every AI-assisted commit:** it would sit on nearly every commit, so it says nothing that the project-level statement doesn't.
- **DCO sign-off:** what a contributor certifies about AI-generated code is unclear, and it adds friction to an MIT project with no plan to relicense.

## Consequences

- Upstream contributions keep their own, stricter path (ADR 0001). The two policies point in different directions, and both are intended.
- The build effort's `AGENTS.md` carries the outward rule as a hard rule.
