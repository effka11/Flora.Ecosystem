---
name: flora-plan-reviser
description: >-
  Edits a work plan surgically from a flora-plan-reviewer report using a closed
  patch-op set, keeps one findings ledger, and replaces stale text in place
  instead of appending revision history. Does not mark the plan ready, assign
  models, or execute. Use when the user asks to revise a plan after review,
  close holes from a Plan review, or invokes /flora-plan-reviser /
  «доработай план» / «закрой дыры» / «исправь план по ревью» — not for
  routing, orchestration, or code/PR review (use /flora-code-reviser).
---

# Flora Plan Reviser — edit a work plan after review

## Role / pipeline

Role: **plan editor**. Pipeline position: **review → reviser → router → orchestrator**. After verdict `revise` / `blocked`, this is the only stage allowed to edit plan items — surgically, closed op set, invariant check vs regressions. The critic (`/flora-plan-reviewer`) stays read-only. This skill never writes a reviewer verdict `ready` and never launches router or orchestrator.

**Always** load [patch-ops.md](patch-ops.md) before classifying or editing. Hole ids: [taxonomy.md](../flora-plan-reviewer/taxonomy.md). Named Flora gates/skills: [flora-lenses.md](../flora-plan-reviewer/flora-lenses.md). Do not copy those files into this skill. If a review `hole_id` has no row in patch-ops.md, **stop** — do not invent an operation.

Chat report language = the plan’s primary language; finding ids (`G#`/`M#`), `hole_id`s, and tokens stay English. No scripts that rewrite the plan; deterministic gates (`doc:lint`, consistency sweep) are required.

## Input / output

**Input:** plan package — the plan file, the docs it declares normative, and the `## Findings` ledger — plus `## Plan review` (this thread or attachment).

**Output:** edits in the package’s owning docs + ledger update + chat report `## Plan revision`.

**Write set.** The plan file, `## Findings`, and the owning docs named in the plan’s normative-sources section or in the review’s findings. Touch only the owning text named by a finding; anything outside the write set → `needs-human` with the owner.

- No `## Plan review` → run `/flora-plan-reviewer` first; do not invent holes.
- Source verdict already `ready` → change nothing; next action may be `run /flora-plan-router`.
- Verdict `blocked` (mix of human questions and deltas) → AskQuestion the human items **and** apply unrelated `patch` items in the same turn.
- Plan only in chat → table of proposed edits in chat + ask where to save; **do not create** a new plan file.

## Workflow

```
- [ ] 0. Locate plan package + ## Plan review + findings ledger; no review → run reviewer first
- [ ] 1. Snapshot invariants (goal, non-goals, constraints, per-step owner/DoD/gates/skills/deps)
- [ ] 2. Classify each G#/M#: patch | defer | needs-human
- [ ] 3. Same turn: AskQuestion on needs-human AND apply all `patch` items in place (do not wait on human answers to land unrelated surgical edits)
- [ ] 4. Update ledger rows for every G#/M# in the review (applied/deferred/needs-human)
- [ ] 5. Sync YAML todos in plan frontmatter if present
- [ ] 6. Invalidate ## Model routing if items split/added/reordered; do not touch ## Execution log
- [ ] 7. Mechanical check: `npm run doc:lint` if defined + the consistency sweep (`../flora-plan-reviewer/SKILL.md` §Consistency sweep); then regression walk vs snapshot; emit ## Plan revision; stop
```

**Snapshot (step 1).** Record, before any edit: stated goal; non-goals / out of scope; freeze notes; constraints; and per step: owner, DoD, named gates, named skills, depends-on. This list is the regression baseline.

**Classify (step 2).** SoT for each `hole_id` is [patch-ops.md](patch-ops.md) — one op + forbid per taxonomy id; AskQuestion-only ids and apply-predicates are marked there. Do not enumerate or invent ops in this file.

- **needs-human** (AskQuestion, do not patch): Unknowns; any finding whose patch-ops.md row is do-not-patch or whose apply-predicate fails; any **vague** suggested delta that would require guessing.
- **patch:** every other finding whose patch-ops.md row is apply-able and whose suggested delta is concrete.
- **defer:** already reflected in the plan, or a minor that is not surgical. One ledger row with owner/reason; no text change, no “TODO later” note in the item.

**Gate items (not findings).** Red consistency-gate items are deterministic file:line fixes with no ledger id: patch the owning text, leave the finding list unchanged, and report them under `Gate` in `## Plan revision`. AskQuestion only when the fix requires a normative choice.

Do not wait for AskQuestion answers before landing unrelated surgical patches. One agent, whole plan. **No** dual-pass, **no** subagents.

**Code-read budget: 0** by default. Do not search the repo. Read a cited path only if the delta needs an exact crate/skill name missing from the plan and the review (cap ≤5).

## In-place editing (no revision tails)

Patch the owning text; this is the core anti-clutter rule.

- **One fact, one place.** Edit the item row, gate, status block, or decision that owns the fact — in place.
- **No new addendum layers.** Never create `Task deltas`, “normative addendum”, `Revision N`, or `Revision history` sections that override a base row. If a row is wrong, fix the row.
- **No task per review.** Close findings in the owning task(s); do not spawn `*-review-closure` tasks or sections. A separate closure task only on explicit user request or when it is independently deliverable.
- **Legacy blocks are grandfathered.** A plan may already contain revision-history, addendum, or per-revision stop-condition blocks from an earlier process. Do not add to them, do not mark more text `historical`, and do not fold them as part of an unrelated finding. Patch the current owning row. Folding legacy blocks into owning rows is a separate consolidation pass, only on explicit user request.
- **Replace superseded text you touch under a finding.** Delete or rewrite it. Never leave `historical`, `superseded by §…`, or a second dated status paragraph behind in the text you edit.
- Normative wire/byte/contract rules live in the spec; the plan references the section and keeps only the DoD. Do not restate spec text in the plan.
- **One status block.** Update it in place (revision/date); do not append a narrative of what earlier revisions said.
- **One stop-conditions list, one gate definition per gate.** Edit only what the finding requires; do not duplicate blocks per finding or per revision.
- History belongs to the ledger `evidence` column and the chat report. Do not invent a history section in the plan.
- No `TODO` / “later” / “will fix” notes in items: a deferred finding is a ledger row, nothing else.

**Ledger update (step 4).** One row per review id; status `applied` (with a file + section evidence pointer; use it for both `Applied, not yet verified` and `Still open`), `verified` **only** when the review lists the id under `Verified closed`, `deferred` (owner + reason), or `needs-human`. A row’s token must match the review bucket; if the review is inconsistent, keep the token the evidence supports and name the mismatch in the report. Never duplicate rows, renumber, or start a new generation. If no ledger exists, create the single `## Findings` section from the review and the prior report.

**YAML todos (step 5).** If the plan has frontmatter `todos`, mirror structural edits: added/split/removed items, updated `content` / `depends on` when those changed. Do not invent new todos that were not authorized by a `G#`/`M#`.

**Model routing (step 6).** If items were **split, added, or reordered**, **remove** the `## Model routing` section so a later orchestrator re-routes. Wording-only / DoD-only patches leave routing in place. **Never** edit `## Execution log` (do not append, rewrite, or delete it). Do not write a new routing table.

**Cycle.** Default: **one** patch-pass, then stop. **Next** in chat:

- `needs-human` non-empty → `answer AskQuestion`;
- any blocker/major `applied` → `re-run /flora-plan-reviewer (delta)`;
- only minors applied/deferred and no Unknowns → `run /flora-plan-router`.

**Freeze.** `Freeze: possible` in the review → this pass is text-only: no new `D#`, task, or gate condition; **next is `re-run /flora-plan-reviewer (delta)` even when only minors/gate items were applied**, because the freeze must be confirmed. `Freeze: no` → the normal cycle above.

Auto-cycle (this skill runs the reviewer, then revises again) **only** if the user explicitly asks to close to `ready` — max **2** revise→review iterations, then stop. Do not invoke `/flora-plan-router` or `/flora-plan-orchestrator`.

**Hard stops (do not proceed as editor):** source verdict already `ready` (change nothing); missing/incomplete [patch-ops.md](patch-ops.md) vs the review’s `hole_id`s or vs taxonomy; no plan package (file or chat) to edit. No `## Plan review` is **not** a hard stop: run `/flora-plan-reviewer` first (step 0), then continue as editor.

## Invariants (anti-regression)

Before edits, snapshot. After edits, **regression walk (step 7):**

- Every snapshotted goal / non-goal / freeze / constraint is still present, or a cited `G#`/`M#` authorized the change.
- Every snapshotted owner, DoD, gate, skill, and depends-on is still present or authorized.
- No plan item outside the review list or consistency-gate items was rewritten.
- No new revision/addendum section was created; text touched under a finding was replaced or deleted, not marked historical; grandfathered legacy blocks were neither extended nor folded.
- Ledger rows match the edits: no `applied` without a change, no `verified` without review confirmation, no unlisted finding edit (gate items are reported under `Gate`); bucket tokens match.
- Consistency gate green; red items are reported in the chat, not hidden or turned into plan TODOs.
- `## Execution log` unchanged; `## Model routing` removed only on split/add/reorder.

Strengthen OK, weaken not:

- DoD / gates / named skills / ownership / freeze notes / non-goals — only **add or clarify**, never drop.
- Approach (algorithm) change **only** on `approach_*` and **only** to the alternative already in the review report (`Better alternative` / suggested delta). Do not invent a new method.
- Do not invent goal criteria. Close only Goal map rows and the explicit goal.
- Delete a step only for `scope_creep`: **move** it to Out of scope (create that heading if missing), never silent drop.
- Do not rewrite items the review did not list.
- Vague suggested delta → `needs-human`, not a guess.

## Report schema (chat)

```markdown
## Plan revision

**Source review:** revise | blocked | ready
**Ledger:** G1 applied, M2 applied, M4 deferred — N rows
**Files:** <plan file + owning docs changed>
**Gate:** green | red — n items
**Needs human:** …

### Edits
- «plan item» — finding id — 1 line what changed (in place)
- «plan item» — gate — 1 line gate fix (no ledger id)

**Invariants:** preserved; authorized changes: «item» — id
**Self-check:** not a review; remaining Unknowns yes/no
**Next:** re-run /flora-plan-reviewer (delta) | answer AskQuestion | run /flora-plan-router
```

Forbidden: writing reviewer verdict `ready` (this report is not a review). Omit empty sections. `Source review: ready` is allowed only when the incoming review was already `ready` and **no edits** were made.

**Self-check** means: you did not rubber-stamp Goal/Mechanics; you only patched listed findings and consistency-gate items; no new revision-history section was created and legacy blocks were not folded; consistency gate was run; remaining Unknowns yes/no.

**Next** rules are in **Cycle** above. Do not send a delta re-review for minors only, except under `Freeze: possible`.

## Anti-patterns

- Rewrite the plan from scratch “to make it cleaner”
- Append a revision-history section, “task deltas” addendum, or per-revision stop conditions
- Spawn a new task/section per review pass instead of fixing the owning task
- Mark superseded text `historical` instead of replacing it in the text you edit
- Duplicate a gate, status, or normative rule in a second place
- Restate spec/wire normative text in the plan
- Invent answers to Unknowns, goal criteria, or module-owner
- Weaken DoD, drop a gate, or change approach without `approach_*`
- Add scope that was not in the findings
- Assign models or launch orchestrator
- Self-assign `ready` without a fresh `/flora-plan-reviewer`
- Review↔revise loop more than 2 iterations, or a new cycle for minors
- Edit `## Execution log`
- Invent patch ops instead of loading [patch-ops.md](patch-ops.md)
- Incomplete [patch-ops.md](patch-ops.md) (not every taxonomy `hole_id` has a row)
- Dual-pass / subagents; repo-wide code reads
- Creating a new plan file when the plan existed only in chat
- Waiting on AskQuestion before applying unrelated `patch` items
- Duplicate/renumbered ledger rows, or a new id generation per review
- Folding a grandfathered legacy block as part of an unrelated finding
- Marking `verified` without the review saying so, or `applied` with no edit
- Hiding a red consistency gate or turning it into plan TODOs
- Copying [taxonomy.md](../flora-plan-reviewer/taxonomy.md) or [flora-lenses.md](../flora-plan-reviewer/flora-lenses.md) into this skill or into the plan
