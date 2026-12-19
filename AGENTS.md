# Agent notes

Read [`CONTEXT.md`](CONTEXT.md) (glossary) and [`docs/adr/`](docs/adr/) before any planning or design work. Use the glossary's terms and avoid the ones it lists under _Avoid_.

Planning is complete: the spec map ([#23](https://github.com/sussurrante/whisper/issues/23)) reached its destination on 2026-12-19 and is closed. There is no code yet. The build runs from the tracking issue [v1 build: Native core + PHP SDK + Laravel provider (#28)](https://github.com/sussurrante/whisper/issues/28), labelled `build:tracking`: its sub-issues are the work items, with native blocked-by. Find, claim and close them with the same sub-issue, frontier and claim commands below, using `28` in place of `<map>`. Issues labelled `hitl` need the maintainer.

## Issue tracker: GitHub Issues on `sussurrante/whisper`

Use the `gh` CLI. `R=sussurrante/whisper`.

### Wayfinding operations

- **Map:** the open issue labelled `wayfinder:map`. None is open today; the spec map, [#23](https://github.com/sussurrante/whisper/issues/23), is closed.
  `gh issue list -R $R -l wayfinder:map`
- **Tickets:** native **sub-issues** of the map, each labelled with exactly one of `wayfinder:research`, `wayfinder:prototype`, `wayfinder:grilling` or `wayfinder:task`. Body: a `## Question` section.
  - Create: `gh issue create -R $R -t "<title>" -l wayfinder:<type> -b "<body>"`, then attach it to the map:
    `gh api -X POST repos/$R/issues/<map>/sub_issues -F sub_issue_id=$(gh api repos/$R/issues/<n> --jq .id)`
  - List: `gh api repos/$R/issues/<map>/sub_issues --paginate --jq '.[] | [.number, .state, (.assignee.login // "-"), .title] | @tsv'`
- **Blocking:** native issue dependencies (create the issues first, then wire them).
  - Add: `gh api -X POST repos/$R/issues/<blocked>/dependencies/blocked_by -F issue_id=$(gh api repos/$R/issues/<blocker> --jq .id)`
  - Read: `gh api repos/$R/issues/<n>/dependencies/blocked_by --jq '.[] | [.number, .state] | @tsv'`
- **Claim:** `gh issue edit <n> -R $R --add-assignee @me`, **before** any work. The assignee is the claim.
- **Frontier:** open sub-issues of the map with no assignee and no open blocker:
  ```sh
  gh api repos/$R/issues/<map>/sub_issues --paginate \
    --jq '.[] | select(.state=="open" and .assignee==null and (.issue_dependencies_summary.blocked_by // 0)==0) | [.number, .title] | @tsv'
  ```
- **Resolve:** post the answer as a comment headed `## Resolution (<date>)`, close the issue (`gh issue close <n> -R $R`), then append one line to the map's **Decisions so far**: `- [<ticket title>](<issue url>): <one-line gist>`. Edit the map body with `gh issue view <map> -R $R --json body --jq .body > map.md`, edit it, then `gh issue edit <map> -R $R -F map.md`. Other sessions may edit it concurrently, so re-read the body immediately before writing.
- **Out of scope:** close the ticket as `not planned` and add one line to the map's **Out of scope**.

### Assets

- **Research** findings: `docs/planning/research/<slug>.md`, written by a background `/research` agent on a `research/<slug>` branch. The ticket links to the file. Merge the branch to `main` once the ticket resolves.
- **Prototypes:** throwaway, under `docs/planning/prototypes/<slug>/`. Commit sources, scripts, READMEs and small result logs only. Models, audio, builds and vendored trees are git-ignored. A prototype is never promoted to production code.
- **ADRs:** `docs/adr/NNNN-<slug>.md`, linked from the ticket that accepted them.

Links in issue bodies are absolute GitHub URLs. Relative links don't resolve in issues.
