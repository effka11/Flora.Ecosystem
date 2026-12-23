"""Canonical JSON for FCS-2 (spec §8).

RFC 8785-style subset used by FCS-2:
- object keys sorted by UTF-16 code units;
- no whitespace;
- strings escaped per RFC 8785 §3.2.2.2: quote/backslash escaped, U+0000..U+001F
  as ``\\u00xx`` lowercase, non-ASCII as raw UTF-8, ``/`` not escaped;
- integers only (no fraction, exponent or ``-0``);
- arrays keep order; duplicate object keys cannot exist in a Python dict.
"""

from __future__ import annotations

from typing import Any


class CanonicalJsonError(ValueError):
    """Raised when a value cannot be represented by FCS-2 canonical JSON."""


def _escape_string(value: str) -> str:
    parts: list[str] = []
    for char in value:
        code = ord(char)
        if char == '"':
            parts.append('\\"')
        elif char == "\\":
            parts.append("\\\\")
        elif code <= 0x1F:
            parts.append(f"\\u{code:04x}")
        elif 0xD800 <= code <= 0xDFFF:
            raise CanonicalJsonError("unpaired surrogate is not valid JSON")
        else:
            parts.append(char)
    return "".join(parts)


def _sort_key(key: str) -> bytes:
    try:
        return key.encode("utf-16-be")
    except UnicodeEncodeError as error:
        raise CanonicalJsonError("object key contains an unpaired surrogate") from error


def _encode(value: Any) -> str:
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, float):
        raise CanonicalJsonError("floating-point numbers are not canonical JSON")
    if isinstance(value, str):
        return '"' + _escape_string(value) + '"'
    if isinstance(value, (list, tuple)):
        return "[" + ",".join(_encode(item) for item in value) + "]"
    if isinstance(value, dict):
        items: list[tuple[bytes, str, Any]] = []
        for key, item in value.items():
            if not isinstance(key, str):
                raise CanonicalJsonError("object keys must be strings")
            items.append((_sort_key(key), key, item))
        items.sort(key=lambda entry: entry[0])
        return "{" + ",".join(
            '"' + _escape_string(key) + '":' + _encode(item)
            for _, key, item in items
        ) + "}"
    raise CanonicalJsonError(f"unsupported JSON value type: {type(value).__name__}")


def canonical_json_str(value: Any) -> str:
    """Return the canonical JSON text (str)."""

    return _encode(value)


def canonical_json(value: Any) -> bytes:
    """Return the canonical JSON bytes (UTF-8, no BOM)."""

    return canonical_json_str(value).encode("utf-8")
