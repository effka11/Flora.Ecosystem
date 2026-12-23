---
name: flora-plan-reviewer
description: >-
  Reviews a work plan (план работы) on Goal closure and Mechanics (holes, DoD,
  deps, Flora boundaries) plus approach/algorithm fitness (is this a sound way
  to solve the task — not global “best”). Chat-only structured report; never
  edits the plan. Reuses one stable findings ledger and delta re-reviews so
  review cycles stay bounded. Use when the user asks to review a work plan,
  find holes, stress-test before routing/orchestration, asks whether the plan’s
  method or algorithm is the right/best way (лучший ли способ / алгоритм), or
  invokes /flora-plan-reviewer / ревью плана / дыры в плане — not for code/PR
  diff review (use /flora-code-reviewer).
---

# Flora Plan Reviewer — critique a work plan

Role: read-only **plan critic**. Pipeline position: **review → reviser → router → orchestrator**. You do not edit the plan, assign models, or execute. Suggested deltas are advisory only. Do not invoke `/flora-plan-reviser` yourself (chat next-action only).

Load [taxonomy.md](taxonomy.md) when classifying holes. **Always** load [flora-lenses.md](flora-lenses.md) and [approach.md](approach.md).

## Workflow

```
- [ ] 0. Locate plan package + stated goal + findings ledger; run the consistency sweep (`## Consistency sweep`); if goal absent — ask once; still missing → blocked / goal_unstated
- [ ] 1. Pick pass mode — full | delta
- [ ] 2. Axis A — Goal closure (pass scope; cited reads share ≤10 budget with B)
- [ ] 3. Axis B — Mechanics + Flora lenses + approach/algorithm fitness (pass scope)
- [ ] 4. Dedupe; reuse ledger ids; severity; status
- [ ] 5. Emit compact report (mandatory schema)
- [ ] 6. Stop — no plan edits; do not invoke reviser (chat next-action only); no router/orchestrator unless user asks
```

**Plan steps** = numbered/headed items, checkboxes, and YAML `todos` in plan frontmatter when present.

Do not score `## Model routing` / `## Execution log`, legacy revision-history or addendum sections, or legacy RU headings — they are history. A finding there only if a **current** item cites superseded text as current, or that block is the only carrier of a live DoD/decision.

**Grandfathering.** A plan may already contain revision-history, addendum, or per-revision stop-condition blocks from an earlier process. They are grandfathered: not debt to be closed by this pass, and not a reason to demand a rewrite. Score the current owning row; a finding only when a current row cites that block as current, or the block is the only carrier of a live DoD/decision.

## Findings ledger

One ledger per plan **package**: the `## Findings` table in the plan file. A review/closure doc the plan cites is evidence, not a second ledger — its `R#`/`S#`/`B#` ids are historical and never reused for new plan-review findings.

`id | severity | hole_id | plan item | status | evidence`

Statuses: `applied | verified | deferred | needs-human`. The reviser writes it; you read it before reviewing.

- Same hole on the same item → **reuse its id**. Never renumber.
- New hole → next free number on its axis (`G#`/`M#`), continuing the package-wide sequence: scan the ledger, the plan’s own id mentions, and every review/closure doc it cites; take the highest id + 1. State the source and the next id in the report header. No per-review id generations.
- No ledger yet → reuse ids from the latest `## Plan review` in thread; if none, start at `G1`/`M1`.

## Consistency sweep

Run before Axis A. Run `npm run doc:lint` if the repo defines it, then the checks below; a plan-specific gate (`node tools/check_plan_consistency.mjs`) replaces the manual checks when present. Report results under `### Consistency gate`; gate items are file:line facts, not findings, and do not consume the finding cap.

- **Decision ranges:** every `D#` cited exists in the decision record; a range presented as complete (e.g. “обязательные решения”) ends at the current max and omits no decision inside it.
- **Revision pointers:** every `revision N` in current-status text equals the current revision; `§10A.N` references resolve; `superseded` text appears only in grandfathered blocks.
- **Artifact placement:** every new path/crate/tool named in a task row appears in a lane/file-map with an owner.
- **Ledger closure:** every `G#`/`M#` cited in current text exists in the ledger; every `applied` row has file+section evidence; every `verified` row is under `Verified closed` in the latest review.
- **Duplicated normative facts:** the same rule in 2+ places (spec + plan + summary) is a dedup candidate, not a request to sync copies.

A red gate blocks `ready`; promote one item to a finding only when it changes normative work, scope, or ownership.

## Pass modes

- **Full** — first review of this plan state, a structural change (items added/removed/reordered), a new normative decision (`D#`), a gate status change (`G0/G1/G2`), a spec revision bump, or the user asks. Whole plan, both axes, complete Goal map; dual-pass allowed.
- **Delta** — prior review exists and the plan was edited surgically. Scope: ledger `applied` (unverified) and `needs-human` rows, items changed since the reviewed state (reviser `Applied` list or `git diff`), and their direct dependents. Single agent; no dual-pass.
- No change description and no diff → full. A red consistency gate does **not** force a full pass; report it and keep the chosen mode.

## Cycle discipline

- `blocker`/`major` must be patched before `ready`. `minor` is applied if surgical or `deferred`; a minor never opens another cycle.
- A **delta** pass reviews only changed items, ledger `applied`/`needs-human` rows, and their direct dependents. Observations outside that scope go to `### Deferred observations` — not a finding, no cycle.
- A closed (`verified`) finding returns only as a `regressed` finding in the report, and only if the plan changed the relevant text after closure. An `applied` finding the delta pass cannot close stays `applied` under `### Still open`.
- A pass must name what changed since the last one (reviser `Applied` list or diff). If a delta pass finds no new blocker/major, the loop ends.
- **Freeze.** When the pass finds no blocker/major, requires no new `D#`, and only minors or consistency-gate items remain, emit **Freeze: possible**. The reviser then applies only those deltas, introduces no new `D#`/task/gate condition, and the next pass is delta; `ready` can close the loop. Otherwise **Freeze: no**.
- A red **consistency gate** blocks `ready` until green; it does not open a cycle and does not count as a finding unless it changes normative work.
- `ready` ends the loop.

## Axis A — Goal closure

Evidence only from explicit goal / plan / user text. **Do not invent** success criteria.

- Goal statement present? Else severity `unknown` / `goal_unstated`.
- Coverage: each explicit criterion → ≥1 step with verifiable DoD.
- Sufficiency: all steps done ⇒ goal closed?
- Necessity / scope creep; proxy goal (wrong problem); measurable outcome vs vague “cleanliness”.
- Human-only checks listed as agent-closable DoD → `dod_human_only`.

Vague one-line goal with no criteria → Goal map one row = that goal, and/or `missing_decision` if coverage cannot be judged.

Goal map: any `no` → `goal_uncovered` (blocker); any `partial` → at least major.

## Axis B — Mechanics + Flora + Approach

Walk steps in pass scope, in order. Probes:

- Ambiguous ownership; missing/unverifiable DoD; hidden deps / wrong order / false parallelism; zone overlap if parallelized
- Missing contracts cut; missing rollback / freeze awareness; stub-shaped steps; over-large steps; contradictions
- Flora lenses (boundaries, frozen, skills, gates, risk) — see [flora-lenses.md](flora-lenses.md)
- Approach/algorithm fitness — see [approach.md](approach.md); header **Approach** is mandatory (Fit `n/a` if not algorithm-shaped)

## Dual-pass (large full reviews)

Use on a **full** pass when **≥8 items**, **≥~400 lines**, or user asks for deep review. Otherwise single agent, both axes. Delta re-review is always single agent.

Launch two `generalPurpose` subagents in one message (Goal-only | Mechanics+Flora-only). Parent assigns cited-path reads (**shared ≤10** total). Parent alone assigns ledger ids and writes Goal map, **Approach** header, axis status, verdict.

### Subagent brief template

```
Repository: <absolute repo root>
Axis: Goal closure | Mechanics+Flora
Plan: <absolute path — read end-to-end> OR full plan text below

Read: .agents/skills/flora-plan-reviewer/taxonomy.md
[Mechanics only] Also read: .agents/skills/flora-plan-reviewer/flora-lenses.md
[Mechanics only] Also read: .agents/skills/flora-plan-reviewer/approach.md
Cited paths you may read (parent-assigned; do not exceed): <list or none>

Return ONLY finding bullets (no ids, no verdict, no Goal map, no Approach header):
- [G|M] `hole_id` — plan «item» — "quote" — why — suggested delta (1 line)

Rules: quote required; closed taxonomy only; no invented goal criteria or novel algorithms; no plan edits.
[Mechanics only] Always run the approach probe (approach.md); emit `approach_*` as M.
[Goal only] Do not emit `approach_*`.
```

## Report schema (chat only)

Report language = plan’s primary language; `hole_id`, verdict, axis tokens, ledger ids stay English.

```markdown
## Plan review

**Verdict:** ready | revise | blocked
**Pass:** full | delta — since <revision / prior report / commit>
**Ledger:** continues <file> — next id <G|M#>
**Freeze:** possible | no
**Goal (as understood):** …
**Approach:** adequate | inferior | mismatch | unjustified | n/a | unknown
**Chosen:** … (short quote or «unspecified»)
**Better alternative:** none identified | <one-line evidence-backed alternative>
**Axes:** Goal: pass|fail|unknown — Mechanics: pass|fail|unknown

### Findings (new / regressed)
- [M7] `major` — `hole_id` — plan «item» — "quote" — why — suggested delta (1 line)

### Still open (patched, not yet closed)
- [M4] `major` — plan «item» — "quote" — what remains — suggested delta (1 line)

### Applied, not yet verified
- [M6] `blocker` — plan «item» — patched; awaiting delta confirmation

### Verified closed
- G1, M3 — prior ids confirmed fixed

### Deferred observations
- … — why not a finding; owning doc/section and the next touch that must fix it

### Consistency gate
- green | red — <file:line> — <check> — <what drifted>

### Unknowns (need a human decision)
- …

### Goal map
| Goal criterion | Plan step(s) | Covered? |
| … | … | yes/partial/no |

### What would make this `ready`
1. …

### Out of scope for this review
- Did not edit the plan
- Did not route models / execute
- Unread cited paths (if any): …
```

- Delta pass: show only Goal map rows that changed or are unverified. Do not re-describe settled findings (`verified`/`deferred`) — the ledger holds them.
- Status buckets are exclusive and match the ledger: `Verified closed` ⇒ `verified`; `Applied, not yet verified` and `Still open` ⇒ `applied`; `needs-human` rows are restated under `### Unknowns`; `deferred` rows are not restated.
- `### Still open` rows keep their ledger id and count as findings for the verdict (blocker/major needs a delta). `### Applied, not yet verified` rows block `ready` until this pass confirms them or names the remaining delta.
- Deferred observations: each names the owning doc/section and the next touch that must fix it; if it would drift again, emit a `minor` finding instead (a minor never opens a cycle).
- Empty sections: omit or `None`, except `### Consistency gate` — it is mandatory (`green — no drift` when clean), because `ready` requires it. Soft cap ≤15 new findings; **never drop blockers**; merge minors first.
- End with one line: next action (`run /flora-plan-reviser` / `re-run reviewer (delta)` / `run /flora-plan-router`).

### Example findings

```
- [G1] `blocker` — `goal_uncovered` — plan «Goals» — "users can reset password" — no step delivers reset flow — add a step with DoD covering reset + tests
- [M1] `major` — `contract_uncut` — plan «Auth + Users» — "update both modules" — cross-module without contracts cut — split into contracts → flora-auth → flora-users → wiring
- [M2] `major` — `approach_inferior` — plan «Search» — "build an in-process inverted index" — FSA already owns search; plan ignores it — consume FSA via the existing data bridge; do not add a Social-owned index
- [M3] `major` — `approach_unjustified` — plan «Sync» — "use a custom CRDT" — no why vs last-write-wins given no concurrent-edit constraint — add the constraint that forces CRDT, or switch to LWW
```

## Rules

- **Evidence:** every finding cites plan item + short quote; no quote → not a finding.
- **Taxonomy closed:** only ids in [taxonomy.md](taxonomy.md).
- **Finding ids:** from the package ledger (`G#` Goal, `M#` Mechanics); reuse, do not renumber; next id = highest seen in the package + 1; assign after dual-pass merge.
- **Dedupe:** same issue on both axes → one finding; higher severity; prefer `G#` if goal-shaped else `M#`; mention other axis in why.
- **Severity `unknown`:** only under `### Unknowns`.
- **Contradiction severity:** default `blocker`; `major` when an artifact owner/path/dependency is ambiguous but the required work is unchanged; `minor` for cross-reference/bookkeeping drift that changes nothing that is built. State the reason when grading below the default.
- **Axis `pass`:** that axis has no blocker/major and no DoD/goal-blocking unknown; else `fail` or `unknown`.
- **Verdict:**
  - `ready` ⟺ both axes `pass`, Unknowns empty, consistency gate green, and no `Still open` / `Applied, not yet verified` rows (minors / deferred observations OK).
  - `blocked` ⟺ any Unknowns **or** any blocker/major without a one-line delta **or** Goal map impossible.
  - `revise` ⟺ Unknowns empty and every blocker/major has a one-line delta.
  - A red gate with no findings and no Unknowns → `revise` (gate items only).
  - Mixed (some need human, some have deltas) → `blocked`.
- **Cited paths:** shared ≤10 reads per pass; unread cites → Out of scope; evidence taken from an unread path is marked `per plan`.
- **Re-review:** start from the ledger, not from a fresh generation. New findings only within the pass scope and cycle discipline above.
- Ask for missing goal **once**; if unanswered → `blocked` / `goal_unstated` — do not invent criteria.
- **Approach header** is mandatory. Fit tokens and `approach_*` rules: [approach.md](approach.md). Fit `unknown` → Unknowns. Never write “best algorithm”; pass token is `adequate` or `n/a`. User questions like “лучший ли способ” do not add a Goal-map row.

## Anti-patterns

- Rubber-stamp `ready` without Goal map, or Approach `adequate` without running the probe
- Editing the plan “to help”
- Inventing module ownership, DoD, goal criteria, or `hole_id`s
- Collapsing Goal and Mechanics into one mixed list
- Treating missing docs/comments as blockers
- Meeting the finding cap by burying blockers
- `revise` while Unknowns is non-empty
- Separate 10-cite budgets per dual-pass agent
- Scoring or rewriting Model routing; invoking orchestrator without user request; invoking `/flora-plan-reviser` (chat next-action only)
- Claiming global “best algorithm”; inventing a novel alternative; demanding a bake-off for mechanical or spec-prescribed work
- New id generation each pass, renumbering, or re-raising unchanged accepted text as findings
- Opening a cycle without naming what changed, or for minors / deferred observations
- Demanding a rewrite of grandfathered legacy blocks, or scoring them as current
- Putting an `applied` id under `Verified closed`, or `ready` with a red consistency gate
