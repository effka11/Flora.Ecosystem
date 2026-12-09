"""Regenerate `fscp_v2_wire_validator_v1.json` from the independent harness.

Run:
    python documents/test-vectors/_gen_fscp_v2_wire_validator_v1.py

The harness (`tools/fscp_harness/wire_validator.py`) owns the case bytes and
the expected §16 codes; this wrapper is the only writer of the frozen artifact
and only serializes `build_vector()`. Re-running must produce identical JSON.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parent.parent
sys.path.insert(0, str(REPO_ROOT / "tools" / "fscp_harness"))

import wire_validator  # noqa: E402

OUTPUT = HERE / "fscp_v2_wire_validator_v1.json"


def main() -> None:
    payload = wire_validator.build_vector()
    text = json.dumps(payload, ensure_ascii=False, indent=2) + "\n"
    with open(OUTPUT, "w", encoding="utf-8", newline="\n") as handle:
        handle.write(text)
    print(
        f"wrote {OUTPUT.relative_to(REPO_ROOT)} "
        f"({len(payload['cases'])} cases, {len(text)} chars)"
    )


if __name__ == "__main__":
    main()
