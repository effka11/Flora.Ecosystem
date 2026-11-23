#!/usr/bin/env python3
"""Generate and verify the architecture documentation blocks.

Source of truth: `tools/architecture.toml`. Generated blocks:
  * `next_architecture.md` §10.1.1 crate registry + mermaid edge list;
  * `documents/plan/status_matrix.md` decision registry.

Generated blocks use `<!-- BEGIN GENERATED:<id> -->` … `<!-- END GENERATED:<id> -->`
markers (`documents/plan/pre_execution_decisions.md` §6). The pre-P1-7 marker format is
still read and is migrated by `--write`.

Usage:
  python tools/architecture_docs.py --check      # fail on drift or registry errors
  python tools/architecture_docs.py --write      # insert, refresh or migrate both blocks
  python tools/architecture_docs.py --self-test  # temp-dir fixtures, no repo writes

Python 3.12 standard library only; no network.
"""

from __future__ import annotations

import argparse
import copy
import difflib
import io
import json
import os
import subprocess
import sys
import tempfile
import tomllib
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable, Iterable, Mapping, Sequence

BEGIN_REGISTRY = "<!-- BEGIN GENERATED:architecture-registry -->"
END_REGISTRY = "<!-- END GENERATED:architecture-registry -->"
BEGIN_DECISIONS = "<!-- BEGIN GENERATED:architecture-decisions -->"
END_DECISIONS = "<!-- END GENERATED:architecture-decisions -->"

# Pre-P1-7 marker format, kept for reading and migration.
LEGACY_BEGIN_REGISTRY = "<!-- architecture-registry:begin -->"
LEGACY_END_REGISTRY = "<!-- architecture-registry:end -->"
LEGACY_BEGIN_DECISIONS = "<!-- architecture-decisions:begin -->"
LEGACY_END_DECISIONS = "<!-- architecture-decisions:end -->"

REGISTRY_TOML = Path("tools/architecture.toml")
NEXT_ARCHITECTURE = Path("next_architecture.md")
STATUS_MATRIX = Path("documents/plan/status_matrix.md")
REGISTRY_ANCHOR = "## 11."

OWN_CRYPTO = "own-crypto"

VALID_CATEGORIES = frozenset(
    {
        "api",
        "shared",
        "migrate",
        "backend-tooling",
        "parity",
        "infrastructure",
        "product",
        "module-root",
        "module-contracts",
        "functional-kernel",
        "functional-contracts",
        "functional-runtime",
        "functional-client",
        "libs",
        "apps-shared",
        "apps-host",
    }
)
VALID_PLATFORMS = frozenset({"host", "portable", "wasm", "mobile"})
VALID_CRATE_STATUSES = frozenset({"existing", "planned"})
VALID_PRODUCT_KINDS = frozenset({"host", "app", "functional"})
VALID_DECISION_STATUSES = frozenset({"accepted", "proposed", "superseded", "deferred"})

CRATE_REQUIRED_FIELDS = ("name", "path", "category", "product", "owner", "platform", "status")
DECISION_REQUIRED_FIELDS = ("id", "status", "owner", "source")


class ArchitectureDocsError(Exception):
    """Fatal setup problem: the generator cannot continue."""


class BlockError(Exception):
    """Malformed generated-block markers in a target document."""


@dataclass(frozen=True)
class DocTarget:
    label: str
    path: Path
    begin: str
    end: str
    anchor: str | None
    render: Callable[[Mapping[str, Any]], list[str]]
    legacy_begin: str | None = None
    legacy_end: str | None = None


# ---------------------------------------------------------------------------
# Loading and validation
# ---------------------------------------------------------------------------


def load_registry(path: Path) -> dict[str, Any]:
    with path.open("rb") as handle:
        return tomllib.load(handle)


def workspace_packages(repo_root: Path) -> list[str]:
    command = ["cargo", "metadata", "--format-version", "1", "--no-deps"]
    try:
        result = subprocess.run(command, cwd=repo_root, capture_output=True, check=True)
    except FileNotFoundError as error:
        raise ArchitectureDocsError("cargo not found on PATH; cannot verify registry completeness") from error
    except subprocess.CalledProcessError as error:
        details = error.stderr.decode("utf-8", errors="replace").strip()
        raise ArchitectureDocsError(f"{' '.join(command)} failed: {details}") from error
    try:
        metadata = json.loads(result.stdout.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ArchitectureDocsError(f"cannot parse cargo metadata output: {error}") from error
    return [package["name"] for package in metadata["packages"]]


def validate_registry(
    registry: Mapping[str, Any],
    repo_root: Path,
    workspace_names: Iterable[str] | None,
) -> list[str]:
    """Return every registry problem; an empty list means the TOML is usable."""
    errors: list[str] = []

    meta = registry.get("meta")
    if not isinstance(meta, Mapping):
        errors.append("architecture.toml: missing [meta] table")
        meta = {}
    if meta.get("schema_version") != 1:
        errors.append(f"architecture.toml: meta.schema_version must be 1, got {meta.get('schema_version')!r}")

    products = registry.get("product", [])
    product_ids: set[str] = set()
    if not products:
        errors.append("architecture.toml: missing [[product]] rows")
    for index, product in enumerate(products, start=1):
        product_id = product.get("id")
        if not product_id:
            errors.append(f"architecture.toml: [[product]] #{index} has no id")
            continue
        if product_id in product_ids:
            errors.append(f'architecture.toml: duplicate [[product]] id "{product_id}"')
        product_ids.add(product_id)
        if product.get("kind") not in VALID_PRODUCT_KINDS:
            errors.append(f'architecture.toml: product "{product_id}" has unknown kind {product.get("kind")!r}')
        if not product.get("owner"):
            errors.append(f'architecture.toml: product "{product_id}" has no owner')
        if not product.get("dirs"):
            errors.append(f'architecture.toml: product "{product_id}" has no dirs')

    crates = registry.get("crate", [])
    if not crates:
        errors.append("architecture.toml: missing [[crate]] rows")
    names: dict[str, int] = {}
    paths: dict[str, int] = {}
    categories_used: set[str] = set()
    existing_names: set[str] = set()
    for index, crate in enumerate(crates, start=1):
        name = crate.get("name")
        path = crate.get("path")
        label = f'[[crate]] "{name}"' if name else f"[[crate]] #{index}"
        for field in CRATE_REQUIRED_FIELDS:
            if not crate.get(field):
                errors.append(f"architecture.toml: {label} has no {field}")

        if name:
            if name in names:
                errors.append(f'architecture.toml: duplicate crate name "{name}" in rows #{names[name]} and #{index}')
            names[name] = index
        if path:
            normalized = path.replace("\\", "/")
            if normalized in paths:
                errors.append(f'architecture.toml: duplicate crate path "{normalized}" in rows #{paths[normalized]} and #{index}')
            paths[normalized] = index

        category = crate.get("category")
        if category:
            if category not in VALID_CATEGORIES:
                errors.append(f'architecture.toml: {label} has unknown category "{category}"')
            categories_used.add(category)
        product = crate.get("product")
        if product and product not in product_ids:
            errors.append(f'architecture.toml: {label} references unknown product "{product}"')
        platform = crate.get("platform")
        if platform and platform not in VALID_PLATFORMS:
            errors.append(f'architecture.toml: {label} has unknown platform "{platform}"')

        status = crate.get("status")
        if status and status not in VALID_CRATE_STATUSES:
            errors.append(f'architecture.toml: {label} has unknown status "{status}"')
        elif status == "planned" and not crate.get("item"):
            errors.append(f'architecture.toml: {label} is planned but has no item (plan §0 rule 12)')
        elif status == "existing":
            if name:
                existing_names.add(name)
            if path and not (repo_root / path).is_dir():
                errors.append(f'architecture.toml: {label} path "{path}" does not exist')

    edges = registry.get("allowed_edges")
    if not isinstance(edges, Mapping) or not edges:
        errors.append("architecture.toml: missing [allowed_edges] table")
        edges = {}
    else:
        for category in sorted(edges):
            if category not in VALID_CATEGORIES:
                errors.append(f'architecture.toml: [allowed_edges] has unknown category "{category}"')
            targets = edges[category]
            if not isinstance(targets, list):
                errors.append(f"architecture.toml: [allowed_edges].{category} must be an array")
                continue
            for target in targets:
                if target != OWN_CRYPTO and target not in VALID_CATEGORIES:
                    errors.append(f'architecture.toml: [allowed_edges].{category} allows unknown category "{target}"')
        for category in sorted(categories_used - set(edges)):
            errors.append(f'architecture.toml: category "{category}" is used by a crate but missing from [allowed_edges]')

    decisions = registry.get("decision", [])
    if not decisions:
        errors.append("architecture.toml: missing [[decision]] rows")
    seen_decisions: set[str] = set()
    for index, decision in enumerate(decisions, start=1):
        decision_id = decision.get("id")
        label = f'[[decision]] "{decision_id}"' if decision_id else f"[[decision]] #{index}"
        for field in DECISION_REQUIRED_FIELDS:
            if not decision.get(field):
                errors.append(f"architecture.toml: {label} has no {field}")
        if decision_id:
            if decision_id in seen_decisions:
                errors.append(f'architecture.toml: duplicate decision id "{decision_id}"')
            seen_decisions.add(decision_id)
        status = decision.get("status")
        if status and status not in VALID_DECISION_STATUSES:
            errors.append(f'architecture.toml: {label} has unknown status "{status}"')
        if status == "superseded" and not decision.get("superseded_by"):
            errors.append(f"architecture.toml: {label} is superseded but has no superseded_by")
        source = decision.get("source")
        if source:
            source_path = source.split("#", 1)[0]
            if not (repo_root / source_path).is_file():
                errors.append(f'architecture.toml: {label} source "{source_path}" does not exist')

    if workspace_names is not None:
        workspace = set(workspace_names)
        for missing in sorted(existing_names - workspace):
            errors.append(f'architecture.toml: crate "{missing}" is marked existing but cargo metadata has no such package')
        for missing in sorted(workspace - existing_names):
            errors.append(f'architecture.toml: workspace package "{missing}" has no existing [[crate]] row')

    return errors


# ---------------------------------------------------------------------------
# Block rendering
# ---------------------------------------------------------------------------


def relative_link(target: str, host_path: Path, repo_root: Path) -> str:
    path_part, _, anchor = target.partition("#")
    relative = os.path.relpath(repo_root / path_part, host_path.parent)
    relative = relative.replace(os.sep, "/")
    return f"{relative}#{anchor}" if anchor else relative


def _cell(value: Any) -> str:
    return " ".join(str(value).split()).replace("|", "\\|")


def _mermaid_edges(edges: Mapping[str, Sequence[str]]) -> list[str]:
    lines: list[str] = []
    own_crypto_declared = False
    for source in sorted(edges):
        for target in sorted(set(edges[source])):
            if target == OWN_CRYPTO:
                if own_crypto_declared:
                    lines.append(f"  {source} -.-> own_crypto")
                else:
                    lines.append(f'  {source} -.->|same module crypto| own_crypto["own-crypto (module crypto crate)"]')
                    own_crypto_declared = True
                continue
            lines.append(f"  {source} --> {target}")
    return lines


def render_registry_block(registry: Mapping[str, Any], toml_link: str) -> list[str]:
    crates = list(registry.get("crate", []))
    ordered = sorted(crates, key=lambda crate: (crate["product"].casefold(), crate["product"], crate["name"]))
    existing = sum(1 for crate in crates if crate["status"] == "existing")
    planned = len(crates) - existing
    lines = [
        BEGIN_REGISTRY,
        "",
        "#### 10.1.1. Crate registry (generated from tools/architecture.toml)",
        "",
        f"Generated by `python tools/architecture_docs.py --write` from [`tools/architecture.toml`]({toml_link}); "
        f"edit the TOML, not this block. Rows: {existing} existing + {planned} planned.",
        "",
        "| Crate | Product | Category | Platform | Status | Owner |",
        "| --- | --- | --- | --- | --- | --- |",
    ]
    for crate in ordered:
        status = "existing" if crate["status"] == "existing" else f"planned ({crate['item']})"
        lines.append(
            f"| `{crate['name']}` | {crate['product']} | {crate['category']} | "
            f"{crate['platform']} | {status} | {crate['owner']} |"
        )
    lines += [
        "",
        "Dependency edges from `[allowed_edges]` (category to category; `own-crypto` is the same module's crypto crate):",
        "",
        "```mermaid",
        "flowchart LR",
    ]
    lines.extend(_mermaid_edges(registry.get("allowed_edges", {})))
    lines += ["```", "", END_REGISTRY]
    return lines


def render_decisions_block(
    registry: Mapping[str, Any],
    toml_link: str,
    host_path: Path,
    repo_root: Path,
) -> list[str]:
    decisions = list(registry.get("decision", []))
    lines = [
        BEGIN_DECISIONS,
        "",
        "## Decision registry (generated from tools/architecture.toml)",
        "",
        f"Generated by `python tools/architecture_docs.py --write` from [`tools/architecture.toml`]({toml_link}); "
        "edit the TOML, not this block. Statuses are normative in the hand-written matrix above and in ADR front matter; this table mirrors them.",
        "",
        "| ID | Status | Owner | Canonical source | Note |",
        "| --- | --- | --- | --- | --- |",
    ]
    for decision in decisions:
        status = decision["status"]
        if decision.get("superseded_by"):
            status = f"{status} → {decision['superseded_by']}"
        source = decision["source"]
        note = _cell(decision.get("note", "")) or "—"
        lines.append(
            f"| `{decision['id']}` | {_cell(status)} | {_cell(decision['owner'])} | "
            f"[`{source}`]({relative_link(source, host_path, repo_root)}) | {note} |"
        )
    lines += ["", END_DECISIONS]
    return lines


def build_targets(repo_root: Path) -> list[DocTarget]:
    next_architecture = repo_root / NEXT_ARCHITECTURE
    status_matrix = repo_root / STATUS_MATRIX
    return [
        DocTarget(
            label=NEXT_ARCHITECTURE.as_posix(),
            path=next_architecture,
            begin=BEGIN_REGISTRY,
            end=END_REGISTRY,
            anchor=REGISTRY_ANCHOR,
            render=lambda registry: render_registry_block(
                registry, relative_link(REGISTRY_TOML.as_posix(), next_architecture, repo_root)
            ),
            legacy_begin=LEGACY_BEGIN_REGISTRY,
            legacy_end=LEGACY_END_REGISTRY,
        ),
        DocTarget(
            label=STATUS_MATRIX.as_posix(),
            path=status_matrix,
            begin=BEGIN_DECISIONS,
            end=END_DECISIONS,
            anchor=None,
            render=lambda registry: render_decisions_block(
                registry,
                relative_link(REGISTRY_TOML.as_posix(), status_matrix, repo_root),
                status_matrix,
                repo_root,
            ),
            legacy_begin=LEGACY_BEGIN_DECISIONS,
            legacy_end=LEGACY_END_DECISIONS,
        ),
    ]


# ---------------------------------------------------------------------------
# Check and write
# ---------------------------------------------------------------------------


def _locate_marker_pair(lines: Sequence[str], begin: str, end: str) -> tuple[int, int] | None:
    starts = [index for index, line in enumerate(lines) if line.strip() == begin]
    ends = [index for index, line in enumerate(lines) if line.strip() == end]
    if not starts and not ends:
        return None
    if len(starts) > 1:
        raise BlockError(f"duplicate marker `{begin}` ({len(starts)} occurrences)")
    if len(ends) > 1:
        raise BlockError(f"duplicate marker `{end}` ({len(ends)} occurrences)")
    if not starts:
        raise BlockError(f"found `{end}` without `{begin}`")
    if not ends:
        raise BlockError(f"found `{begin}` without `{end}`")
    if ends[0] < starts[0]:
        raise BlockError(f"`{end}` appears before `{begin}`")
    return starts[0], ends[0]


def locate_block(lines: Sequence[str], target: DocTarget) -> tuple[int, int, bool] | None:
    """Return (start, end, used_legacy_markers) for the target's generated block."""
    canonical = _locate_marker_pair(lines, target.begin, target.end)
    legacy = None
    if target.legacy_begin and target.legacy_end:
        legacy = _locate_marker_pair(lines, target.legacy_begin, target.legacy_end)
    if canonical is not None and legacy is not None:
        raise BlockError("both current and legacy generated-block markers are present; remove the legacy block")
    if canonical is not None:
        return canonical[0], canonical[1], False
    if legacy is not None:
        return legacy[0], legacy[1], True
    return None


def _dump_file(label: str, text: str) -> None:
    print(f"--- {label} ---")
    print(text, end="" if text.endswith("\n") else "\n")


def _print_diff(label: str, actual: Sequence[str], block: Sequence[str]) -> None:
    diff = difflib.unified_diff(
        list(actual),
        list(block),
        fromfile=f"{label} (on disk)",
        tofile=f"{label} (generated)",
        lineterm="",
        n=3,
    )
    print("\n".join(diff))


def _check_target(target: DocTarget, block: Sequence[str], verbose: bool) -> list[str]:
    if not target.path.is_file():
        return [f"{target.label}: file not found"]
    text = target.path.read_text(encoding="utf-8")
    lines = text.splitlines()
    try:
        located = locate_block(lines, target)
    except BlockError as error:
        return [f"{target.label}: {error}"]
    if located is None:
        if verbose:
            _dump_file(target.label, text)
            _print_diff(target.label, [], block)
        return [f"{target.label}: missing generated block markers `{target.begin}` / `{target.end}`"]
    start, stop, used_legacy = located
    actual = lines[start : stop + 1]
    errors: list[str] = []
    if used_legacy:
        errors.append(f"{target.label}: generated block uses legacy markers; run --write to migrate")
    if actual != list(block):
        if verbose:
            _dump_file(target.label, text)
            _print_diff(target.label, actual, block)
        errors.append(f"{target.label}: generated block differs from tools/architecture.toml")
    return errors


def check_docs(registry: Mapping[str, Any], targets: Sequence[DocTarget], verbose: bool = True) -> int:
    failures = 0
    for target in targets:
        errors = _check_target(target, target.render(registry), verbose)
        for error in errors:
            print(f"architecture-docs: {error}", file=sys.stderr)
        if errors:
            failures += 1
    if failures:
        print("architecture-docs: run `python tools/architecture_docs.py --write` to refresh the blocks.", file=sys.stderr)
        return 1
    crates = list(registry.get("crate", []))
    existing = sum(1 for crate in crates if crate["status"] == "existing")
    print(
        f"architecture-docs: {existing} existing + {len(crates) - existing} planned crates and "
        f"{len(registry.get('decision', []))} decisions are in sync."
    )
    return 0


def _write_target(target: DocTarget, block: Sequence[str]) -> bool:
    if not target.path.is_file():
        raise BlockError("file not found")
    text = target.path.read_text(encoding="utf-8")
    lines = text.splitlines()
    located = locate_block(lines, target)
    if located is not None:
        start, stop, _used_legacy = located
        new_lines = lines[:start] + list(block) + lines[stop + 1 :]
    elif target.anchor is not None:
        index = next((i for i, line in enumerate(lines) if line.startswith(target.anchor)), None)
        if index is None:
            raise BlockError(f"anchor `{target.anchor}` not found; cannot insert the generated block")
        prefix = lines[:index]
        if prefix and prefix[-1].strip():
            prefix.append("")
        new_lines = prefix + list(block) + [""] + lines[index:]
    else:
        new_lines = list(lines)
        if new_lines and new_lines[-1].strip():
            new_lines.append("")
        new_lines += list(block)
    new_text = "\n".join(new_lines).rstrip("\n") + "\n"
    if new_text == text:
        return False
    target.path.write_text(new_text, encoding="utf-8", newline="\n")
    return True


def write_docs(registry: Mapping[str, Any], targets: Sequence[DocTarget]) -> int:
    for target in targets:
        try:
            changed = _write_target(target, target.render(registry))
        except BlockError as error:
            print(f"architecture-docs: {target.label}: {error}", file=sys.stderr)
            return 1
        state = "updated" if changed else "already up to date"
        print(f"architecture-docs: {target.label}: {state}")
    return 0


# ---------------------------------------------------------------------------
# Self-test — temp-dir fixtures only
# ---------------------------------------------------------------------------

FIXTURE_TOML = """
[meta]
schema_version = 1

[generator]
status = "implemented"

[[product]]
id = "host"
kind = "host"
owner = "host owner"
dirs = ["backend/crates"]

[[product]]
id = "social-web"
kind = "app"
owner = "web lead"
dirs = ["apps/web"]

[[crate]]
name = "alpha"
path = "backend/crates/alpha"
category = "api"
product = "host"
owner = "host owner"
platform = "host"
status = "existing"

[[crate]]
name = "web-server"
path = "apps/social_web/server"
category = "apps-host"
product = "social-web"
owner = "web lead"
platform = "host"
status = "planned"
item = "P4-2a"

[allowed_edges]
api = ["shared"]
apps-host = ["libs", "functional-contracts"]
libs = []
shared = []
functional-contracts = ["shared"]

[[decision]]
id = "ADR-00"
status = "accepted"
owner = "architect"
source = "documents/adr/ADR-00-fixture.md"

[[decision]]
id = "ADR-01"
status = "superseded"
superseded_by = "ADR-02"
owner = "architect"
source = "documents/adr/ADR-01-fixture.md"

[[decision]]
id = "choice-40"
status = "accepted"
owner = "security owner"
source = "documents/plan/choice-record.md#7"
note = "fixture choice"
"""

FIXTURE_NEXT_ARCHITECTURE = """# Fixture architecture

### 10.1. Inventory

| Crate | Owner |
| --- | --- |
| `alpha` | host owner |

**Notes.** Hand-written text stays untouched.

---

## 11. Waves

Text after the anchor.
"""

FIXTURE_STATUS_MATRIX = """# Fixture matrix

| Decision | Current |
| --- | --- |
| ADR-00 | accepted |
"""


def _fixture_repo(root: Path) -> None:
    (root / "tools").mkdir()
    (root / "documents" / "adr").mkdir(parents=True)
    (root / "documents" / "plan").mkdir(parents=True)
    (root / "backend" / "crates" / "alpha").mkdir(parents=True)
    (root / "documents" / "adr" / "ADR-00-fixture.md").write_text("# ADR-00 fixture\n", encoding="utf-8")
    (root / "documents" / "adr" / "ADR-01-fixture.md").write_text("# ADR-01 fixture\n", encoding="utf-8")
    (root / "documents" / "plan" / "choice-record.md").write_text("# Choice record\n", encoding="utf-8")
    (root / "tools" / "architecture.toml").write_text(FIXTURE_TOML, encoding="utf-8")
    (root / NEXT_ARCHITECTURE).write_text(FIXTURE_NEXT_ARCHITECTURE, encoding="utf-8")
    (root / STATUS_MATRIX).write_text(FIXTURE_STATUS_MATRIX, encoding="utf-8")


class _SelfTest:
    def __init__(self) -> None:
        self.checks = 0
        self.failures: list[str] = []

    def expect(self, condition: bool, message: str) -> None:
        self.checks += 1
        if not condition:
            self.failures.append(message)

    def expect_in(self, needle: str, haystack: Iterable[str], message: str) -> None:
        self.expect(any(needle in item for item in haystack), f"{message} (missing substring {needle!r})")


def _mutated(registry: Mapping[str, Any]) -> dict[str, Any]:
    return copy.deepcopy(dict(registry))


def run_self_test() -> int:
    test = _SelfTest()
    with tempfile.TemporaryDirectory(prefix="architecture-docs-") as raw_root:
        root = Path(raw_root)
        _fixture_repo(root)
        registry = load_registry(root / REGISTRY_TOML)
        targets = build_targets(root)
        workspace = ["alpha"]

        validation = validate_registry(registry, root, workspace)
        test.expect(not validation, f"fixture registry must be valid, got {validation}")

        # 1. --write inserts both blocks, preserving hand-written content.
        result = write_docs(registry, targets)
        test.expect(result == 0, f"write_docs on fixtures returned {result}")
        next_text = (root / NEXT_ARCHITECTURE).read_text(encoding="utf-8")
        matrix_text = (root / STATUS_MATRIX).read_text(encoding="utf-8")
        test.expect(BEGIN_REGISTRY in next_text and END_REGISTRY in next_text, "registry markers not inserted")
        test.expect(BEGIN_DECISIONS in matrix_text and END_DECISIONS in matrix_text, "decision markers not inserted")
        test.expect(
            LEGACY_BEGIN_REGISTRY not in next_text and LEGACY_END_REGISTRY not in next_text,
            "legacy registry markers present after first write",
        )
        test.expect(
            LEGACY_BEGIN_DECISIONS not in matrix_text and LEGACY_END_DECISIONS not in matrix_text,
            "legacy decision markers present after first write",
        )
        test.expect("#### 10.1.1. Crate registry (generated from tools/architecture.toml)" in next_text, "registry heading missing")
        test.expect("## Decision registry (generated from tools/architecture.toml)" in matrix_text, "decision heading missing")
        test.expect("planned (P4-2a)" in next_text, "planned row does not show its item")
        test.expect(next_text.index(BEGIN_REGISTRY) < next_text.index("## 11."), "registry block is not before ## 11")
        test.expect("| `alpha` | host owner |" in next_text, "hand-written §10.1 row was modified")
        test.expect("superseded → ADR-02" in matrix_text, "superseded_by is not rendered")

        # 2. Idempotency: a second write changes nothing.
        before = (
            (root / NEXT_ARCHITECTURE).read_bytes(),
            (root / STATUS_MATRIX).read_bytes(),
        )
        result = write_docs(registry, targets)
        after = (
            (root / NEXT_ARCHITECTURE).read_bytes(),
            (root / STATUS_MATRIX).read_bytes(),
        )
        test.expect(result == 0, "second write_docs failed")
        test.expect(before == after, "write_docs is not idempotent")

        # 3. A clean file passes --check.
        test.expect(check_docs(registry, targets, verbose=False) == 0, "clean fixture does not pass check_docs")

        # 4. Drift is detected and reported with a unified diff.
        drifted = next_text.replace("| `alpha` | host | api |", "| `alpha` | host | shared |", 1)
        test.expect(drifted != next_text, "fixture drift mutation did not apply")
        (root / NEXT_ARCHITECTURE).write_text(drifted, encoding="utf-8")
        test.expect(check_docs(registry, targets, verbose=False) == 1, "drift was not detected")
        captured_out = _capture(lambda: check_docs(registry, targets, verbose=True))
        test.expect("(generated)" in captured_out, "drift report did not include a unified diff")
        test.expect("(on disk)" in captured_out, "drift report did not include the on-disk block")
        (root / NEXT_ARCHITECTURE).write_text(next_text, encoding="utf-8")
        test.expect(check_docs(registry, targets, verbose=False) == 0, "restored fixture does not pass check_docs")

        # 5. Missing end marker is reported.
        broken = next_text.replace(f"{END_REGISTRY}\n", "", 1)
        (root / NEXT_ARCHITECTURE).write_text(broken, encoding="utf-8")
        test.expect(check_docs(registry, targets, verbose=False) == 1, "broken markers were not detected")
        captured_err = _capture(lambda: check_docs(registry, targets, verbose=False), stderr=True)
        test.expect(BEGIN_REGISTRY in captured_err, "broken marker error does not name the begin marker")
        (root / NEXT_ARCHITECTURE).write_text(next_text, encoding="utf-8")

        # 6. Completely missing block is reported.
        (root / NEXT_ARCHITECTURE).write_text(FIXTURE_NEXT_ARCHITECTURE, encoding="utf-8")
        test.expect(check_docs(registry, targets, verbose=False) == 1, "missing block was not detected")
        captured_err = _capture(lambda: check_docs(registry, targets, verbose=False), stderr=True)
        test.expect_in("missing generated block markers", [captured_err], "missing-block error text")
        test.expect(write_docs(registry, targets) == 0, "re-inserting a missing block failed")
        test.expect(check_docs(registry, targets, verbose=False) == 0, "re-inserted block does not pass check_docs")

        # 6b. Legacy markers are reported by --check and migrated by --write.
        legacy_next = next_text.replace(BEGIN_REGISTRY, LEGACY_BEGIN_REGISTRY).replace(END_REGISTRY, LEGACY_END_REGISTRY)
        test.expect(
            LEGACY_BEGIN_REGISTRY in legacy_next and LEGACY_END_REGISTRY in legacy_next,
            "legacy registry fixture not built",
        )
        (root / NEXT_ARCHITECTURE).write_text(legacy_next, encoding="utf-8")
        test.expect(check_docs(registry, targets, verbose=False) == 1, "legacy registry markers were not reported")
        captured_err = _capture(lambda: check_docs(registry, targets, verbose=False), stderr=True)
        test.expect_in("legacy markers", [captured_err], "legacy-marker error text")
        test.expect(write_docs(registry, targets) == 0, "legacy registry migration failed")
        migrated = (root / NEXT_ARCHITECTURE).read_text(encoding="utf-8")
        test.expect(BEGIN_REGISTRY in migrated and END_REGISTRY in migrated, "canonical registry markers missing after migration")
        test.expect(
            LEGACY_BEGIN_REGISTRY not in migrated and LEGACY_END_REGISTRY not in migrated,
            "legacy registry markers survived migration",
        )
        test.expect(check_docs(registry, targets, verbose=False) == 0, "migrated registry fixture does not pass check_docs")

        legacy_matrix = matrix_text.replace(BEGIN_DECISIONS, LEGACY_BEGIN_DECISIONS).replace(END_DECISIONS, LEGACY_END_DECISIONS)
        (root / STATUS_MATRIX).write_text(legacy_matrix, encoding="utf-8")
        test.expect(check_docs(registry, targets, verbose=False) == 1, "legacy decision markers were not reported")
        test.expect(write_docs(registry, targets) == 0, "legacy decision migration failed")
        migrated_matrix = (root / STATUS_MATRIX).read_text(encoding="utf-8")
        test.expect(
            BEGIN_DECISIONS in migrated_matrix and END_DECISIONS in migrated_matrix,
            "canonical decision markers missing after migration",
        )
        test.expect(
            LEGACY_BEGIN_DECISIONS not in migrated_matrix and LEGACY_END_DECISIONS not in migrated_matrix,
            "legacy decision markers survived migration",
        )
        test.expect(check_docs(registry, targets, verbose=False) == 0, "migrated decision fixture does not pass check_docs")

        # 7. Generation is deterministic and independent of TOML row order.
        reversed_registry = _mutated(registry)
        reversed_registry["crate"] = list(reversed(reversed_registry["crate"]))
        test.expect(
            targets[0].render(registry) == targets[0].render(reversed_registry),
            "registry block depends on TOML crate order",
        )
        test.expect(
            targets[1].render(registry) == targets[1].render(registry),
            "decision block is not repeatable",
        )

        # 8. Validation failures carry names and paths.
        duplicate = _mutated(registry)
        duplicate["crate"].append(dict(duplicate["crate"][0]))
        test.expect_in("duplicate crate name", validate_registry(duplicate, root, workspace), "duplicate name")

        missing_item = _mutated(registry)
        del missing_item["crate"][1]["item"]
        test.expect_in("has no item", validate_registry(missing_item, root, workspace), "planned row without item")

        unknown_product = _mutated(registry)
        unknown_product["crate"][0]["product"] = "nope"
        test.expect_in("unknown product", validate_registry(unknown_product, root, workspace), "unknown product")

        missing_path = _mutated(registry)
        missing_path["crate"][0]["path"] = "backend/crates/missing"
        test.expect_in("does not exist", validate_registry(missing_path, root, workspace), "missing crate path")

        missing_row = _mutated(registry)
        test.expect_in("has no existing [[crate]] row", validate_registry(missing_row, root, ["alpha", "beta"]), "workspace extra")

        extra_row = _mutated(registry)
        test.expect_in(
            "cargo metadata has no such package",
            validate_registry(extra_row, root, []),
            "registry row without workspace package",
        )

        bad_schema = _mutated(registry)
        bad_schema["meta"]["schema_version"] = 2
        test.expect_in("schema_version", validate_registry(bad_schema, root, workspace), "schema_version guard")

        bad_decision = _mutated(registry)
        bad_decision["decision"][0]["source"] = "documents/adr/missing.md"
        test.expect_in("does not exist", validate_registry(bad_decision, root, workspace), "decision source")

    if test.failures:
        for failure in test.failures:
            print(f"architecture-docs self-test: FAIL {failure}", file=sys.stderr)
        print(f"architecture-docs self-test: {len(test.failures)} of {test.checks} checks failed", file=sys.stderr)
        return 1
    print(f"architecture-docs self-test: {test.checks} checks passed")
    return 0


def _capture(call: Callable[[], int], stderr: bool = False) -> str:
    buffer = io.StringIO()
    context = redirect_stderr(buffer) if stderr else redirect_stdout(buffer)
    with context:
        call()
    return buffer.getvalue()


# ---------------------------------------------------------------------------
# CLI
# ---------------------------------------------------------------------------


def _configure_stdio() -> None:
    for stream in (sys.stdout, sys.stderr):
        reconfigure = getattr(stream, "reconfigure", None)
        if reconfigure is None:
            continue
        try:
            reconfigure(encoding="utf-8", errors="replace")
        except (OSError, ValueError):
            pass


def main(argv: Sequence[str]) -> int:
    _configure_stdio()
    parser = argparse.ArgumentParser(
        prog="architecture_docs.py",
        description="Generate and verify architecture doc blocks from tools/architecture.toml.",
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true", help="fail when a generated block is missing or out of date")
    mode.add_argument("--write", action="store_true", help="insert or refresh the generated blocks")
    mode.add_argument("--self-test", action="store_true", help="run temp-dir fixture tests and exit")
    args = parser.parse_args(list(argv))

    if args.self_test:
        return run_self_test()

    repo_root = Path(__file__).resolve().parent.parent
    try:
        registry = load_registry(repo_root / REGISTRY_TOML)
        packages = workspace_packages(repo_root)
    except ArchitectureDocsError as error:
        print(f"architecture-docs: {error}", file=sys.stderr)
        return 1
    except tomllib.TOMLDecodeError as error:
        print(f"architecture-docs: {REGISTRY_TOML.as_posix()}: {error}", file=sys.stderr)
        return 1

    errors = validate_registry(registry, repo_root, packages)
    if errors:
        for error in errors:
            print(f"architecture-docs: {error}", file=sys.stderr)
        return 1

    targets = build_targets(repo_root)
    if args.write:
        return write_docs(registry, targets)
    return check_docs(registry, targets)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
