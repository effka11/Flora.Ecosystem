"""Fetch and pin the minimal NIST ACVP FIPS 203/204 KAT cases.

Run once (or when re-pinning) with network access:
    python tools/fscp_harness/kat.py

The self-test uses only the checked-in ``kat/*.json`` files.
"""

from __future__ import annotations

import hashlib
import json
import urllib.request
from pathlib import Path

BASE = "https://raw.githubusercontent.com/usnistgov/ACVP-Server/master/gen-val/json-files"
OUT_DIR = Path(__file__).resolve().parent / "kat"

SOURCES = {
    "ml_kem_keygen": ("ML-KEM-keyGen-FIPS203", "prompt.json", "expectedResults.json"),
    "ml_kem_encapdecap": (
        "ML-KEM-encapDecap-FIPS203",
        "prompt.json",
        "expectedResults.json",
    ),
    "ml_dsa_keygen": ("ML-DSA-keyGen-FIPS204", "prompt.json", "expectedResults.json"),
    "ml_dsa_siggen": ("ML-DSA-sigGen-FIPS204", "prompt.json", "expectedResults.json"),
    "ml_dsa_sigver": ("ML-DSA-sigVer-FIPS204", "prompt.json", "expectedResults.json"),
}


def _fetch(url: str) -> bytes:
    request = urllib.request.Request(
        url, headers={"User-Agent": "flora-fscp-harness-provenance"}
    )
    with urllib.request.urlopen(request, timeout=120) as response:
        return response.read()


def _load(directory: str, name: str) -> tuple[dict, str]:
    url = f"{BASE}/{directory}/{name}"
    raw = _fetch(url)
    return json.loads(raw), hashlib.sha256(raw).hexdigest()


def _group_by_tg(groups: list[dict]) -> dict[int, dict]:
    return {group["tgId"]: group for group in groups}


def _case(group: dict, tc_id: str) -> dict:
    for test in group["tests"]:
        if test["tcId"] == tc_id:
            return test
    raise KeyError(f"tcId {tc_id} not found in group {group['tgId']}")


def _write(name: str, payload: dict) -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    path = OUT_DIR / name
    path.write_text(
        json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8"
    )
    print(f"wrote {path}")


def main() -> None:
    # ML-KEM-768 keyGen
    prompt, prompt_sha = _load(*SOURCES["ml_kem_keygen"][:2])
    expected, expected_sha = _load(
        SOURCES["ml_kem_keygen"][0], SOURCES["ml_kem_keygen"][2]
    )
    prompt_group = next(
        group
        for group in prompt["testGroups"]
        if group["parameterSet"] == "ML-KEM-768"
    )
    expected_group = _group_by_tg(expected["testGroups"])[prompt_group["tgId"]]
    prompt_case = prompt_group["tests"][0]
    expected_case = _case(expected_group, prompt_case["tcId"])
    _write(
        "ml_kem_768.json",
        {
            "algorithm": "ML-KEM-768",
            "revision": "FIPS 203",
            "source": {
                "prompt": f"{BASE}/ML-KEM-keyGen-FIPS203/prompt.json",
                "promptSha256": prompt_sha,
                "expected": f"{BASE}/ML-KEM-keyGen-FIPS203/expectedResults.json",
                "expectedSha256": expected_sha,
                "group": prompt_group["tgId"],
                "tcId": prompt_case["tcId"],
            },
            "keyGen": {
                "d": prompt_case["d"],
                "z": prompt_case["z"],
                "ek": expected_case["ek"],
                "dk": expected_case["dk"],
            },
        },
    )

    # ML-KEM-768 encapsulation / decapsulation
    prompt, prompt_sha = _load(*SOURCES["ml_kem_encapdecap"][:2])
    expected, expected_sha = _load(
        SOURCES["ml_kem_encapdecap"][0], SOURCES["ml_kem_encapdecap"][2]
    )
    groups = prompt["testGroups"]
    expected_groups = _group_by_tg(expected["testGroups"])
    kem: dict[str, dict] = {}
    for function in ("encapsulation", "decapsulation"):
        prompt_group = next(
            group
            for group in groups
            if group["parameterSet"] == "ML-KEM-768"
            and group["function"] == function
        )
        expected_group = expected_groups[prompt_group["tgId"]]
        prompt_case = prompt_group["tests"][0]
        expected_case = _case(expected_group, prompt_case["tcId"])
        key = "encapsulation" if function == "encapsulation" else "decapsulation"
        kem[key] = {
            "tcId": prompt_case["tcId"],
            "group": prompt_group["tgId"],
            **{k: v for k, v in prompt_case.items() if k != "tcId"},
            **{k: v for k, v in expected_case.items() if k != "tcId"},
        }
    existing = json.loads((OUT_DIR / "ml_kem_768.json").read_text(encoding="utf-8"))
    existing["source"]["encapDecap"] = {
        "prompt": f"{BASE}/ML-KEM-encapDecap-FIPS203/prompt.json",
        "promptSha256": prompt_sha,
        "expected": f"{BASE}/ML-KEM-encapDecap-FIPS203/expectedResults.json",
        "expectedSha256": expected_sha,
    }
    existing.update(kem)
    _write("ml_kem_768.json", existing)

    # ML-DSA-65 keyGen
    prompt, prompt_sha = _load(*SOURCES["ml_dsa_keygen"][:2])
    expected, expected_sha = _load(
        SOURCES["ml_dsa_keygen"][0], SOURCES["ml_dsa_keygen"][2]
    )
    prompt_group = next(
        group
        for group in prompt["testGroups"]
        if group["parameterSet"] == "ML-DSA-65"
    )
    expected_group = _group_by_tg(expected["testGroups"])[prompt_group["tgId"]]
    prompt_case = prompt_group["tests"][0]
    expected_case = _case(expected_group, prompt_case["tcId"])
    dsa: dict = {
        "algorithm": "ML-DSA-65",
        "revision": "FIPS 204",
        "source": {
            "keyGen": {
                "prompt": f"{BASE}/ML-DSA-keyGen-FIPS204/prompt.json",
                "promptSha256": prompt_sha,
                "expected": f"{BASE}/ML-DSA-keyGen-FIPS204/expectedResults.json",
                "expectedSha256": expected_sha,
                "group": prompt_group["tgId"],
                "tcId": prompt_case["tcId"],
            }
        },
        "keyGen": {
            "seed": prompt_case["seed"],
            "pk": expected_case["pk"],
            "sk": expected_case["sk"],
        },
    }

    # ML-DSA-65 deterministic pure external sigGen
    prompt, prompt_sha = _load(*SOURCES["ml_dsa_siggen"][:2])
    expected, expected_sha = _load(
        SOURCES["ml_dsa_siggen"][0], SOURCES["ml_dsa_siggen"][2]
    )
    prompt_group = next(
        group
        for group in prompt["testGroups"]
        if group["parameterSet"] == "ML-DSA-65"
        and group.get("deterministic") is True
        and group.get("signatureInterface") == "external"
        and group.get("preHash") == "pure"
    )
    expected_group = _group_by_tg(expected["testGroups"])[prompt_group["tgId"]]
    prompt_case = prompt_group["tests"][0]
    expected_case = _case(expected_group, prompt_case["tcId"])
    dsa["source"]["sigGen"] = {
        "prompt": f"{BASE}/ML-DSA-sigGen-FIPS204/prompt.json",
        "promptSha256": prompt_sha,
        "expected": f"{BASE}/ML-DSA-sigGen-FIPS204/expectedResults.json",
        "expectedSha256": expected_sha,
        "group": prompt_group["tgId"],
        "tcId": prompt_case["tcId"],
    }
    dsa["sigGen"] = {
        "sk": prompt_case["sk"],
        "message": prompt_case["message"],
        "context": prompt_case["context"],
        "signature": expected_case["signature"],
    }

    # ML-DSA-65 sigVer: one valid and one invalid case
    prompt, prompt_sha = _load(*SOURCES["ml_dsa_sigver"][:2])
    expected, expected_sha = _load(
        SOURCES["ml_dsa_sigver"][0], SOURCES["ml_dsa_sigver"][2]
    )
    prompt_groups = [
        group
        for group in prompt["testGroups"]
        if group["parameterSet"] == "ML-DSA-65"
        and group.get("signatureInterface") == "external"
        and group.get("preHash") == "pure"
    ]
    ver_cases: dict[str, dict] = {}
    for prompt_group in prompt_groups:
        expected_group = _group_by_tg(expected["testGroups"])[prompt_group["tgId"]]
        for prompt_case in prompt_group["tests"]:
            expected_case = _case(expected_group, prompt_case["tcId"])
            verdict = (
                "valid" if expected_case["testPassed"] == "True" else "invalid"
            )
            if verdict in ver_cases:
                continue
            ver_cases[verdict] = {
                "tcId": prompt_case["tcId"],
                "group": prompt_group["tgId"],
                "pk": prompt_case["pk"],
                "message": prompt_case["message"],
                "context": prompt_case["context"],
                "signature": prompt_case["signature"],
                "testPassed": expected_case["testPassed"],
            }
            if len(ver_cases) == 2:
                break
        if len(ver_cases) == 2:
            break
    if "invalid" not in ver_cases:
        raise RuntimeError(f"expected an invalid ML-DSA-65 sigVer case, got {ver_cases.keys()}")
    dsa["source"]["sigVer"] = {
        "prompt": f"{BASE}/ML-DSA-sigVer-FIPS204/prompt.json",
        "promptSha256": prompt_sha,
        "expected": f"{BASE}/ML-DSA-sigVer-FIPS204/expectedResults.json",
        "expectedSha256": expected_sha,
        "groups": sorted({case["group"] for case in ver_cases.values()}),
        "note": "The ACVP sample file contains invalid signature cases only; valid verification is covered by sigGen.",
    }
    dsa["sigVer"] = ver_cases
    _write("ml_dsa_65.json", dsa)


if __name__ == "__main__":
    main()
