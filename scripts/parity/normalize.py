#!/usr/bin/env python3
"""Normalise legacy ECDAT output into deterministic Orion parity oracles.

The legacy scanner emits random identifiers and wall-clock timestamps.  This
script turns its ``ScanResult`` JSON into a stable, sorted findings array and
its CycloneDX output into a stable CBOM so that regenerating the goldens is
idempotent.

Only the Python standard library is used.

Usage::

    python normalize.py --fixture-root tests/fixtures/demo_repo result.json
    python normalize.py --format cbom --fixture-root tests/fixtures/demo_repo cbom.json
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path
from typing import Any


def _join(value: Any, name: str) -> Any:
    """Return ``value[name]`` or ``None`` when the key is absent."""
    return value.get(name) if isinstance(value, dict) else None


def _relative_path(raw: str, fixture_root: Path) -> str:
    """Make *raw* relative to *fixture_root* and always use forward slashes."""
    path = Path(raw)
    try:
        relative = path.resolve().relative_to(fixture_root.resolve())
    except (OSError, ValueError):
        # Fall back to a lexical strip for paths that do not exist relative to
        # the root (e.g. Windows-style paths on a POSIX host).
        try:
            relative = path.relative_to(fixture_root)
        except ValueError:
            relative = path
    return relative.as_posix()


def _round4(value: Any) -> float | None:
    """Round *value* to four decimal places, preserving ``None``."""
    if value is None:
        return None
    return round(float(value), 4)


def _sort_key(finding: dict[str, Any]) -> tuple[Any, ...]:
    """Total, deterministic ordering with ``(path, line, family)`` first."""
    key_size = finding["key_size_bits"]
    return (
        finding["path"],
        finding["line"],
        finding["algorithm_family"],
        finding["matched_text"],
        finding["asset_type"],
        -1 if key_size is None else int(key_size),
        finding["confidence"],
        finding["risk_level"] or "",
    )


def normalize_findings(data: dict[str, Any], fixture_root: Path) -> list[dict[str, Any]]:
    """Join detections with risk assessments and recommendations."""
    risks = {
        assessment["detection_id"]: assessment
        for assessment in data.get("risk_assessments", [])
    }
    recommendations = {
        recommendation["detection_id"]: recommendation
        for recommendation in data.get("recommendations", [])
    }

    findings: list[dict[str, Any]] = []
    for detection in data.get("detections", []):
        detection_id = detection["id"]
        risk = risks.get(detection_id, {})
        recommendation = recommendations.get(detection_id, {})
        findings.append(
            {
                "path": _relative_path(detection["file_path"], fixture_root),
                "line": detection["line_number"],
                "algorithm_family": detection["algorithm_family"],
                "matched_text": detection["matched_text"],
                "asset_type": detection["asset_type"],
                "key_size_bits": detection.get("key_size_bits"),
                "quantum_vulnerable": detection["quantum_vulnerable"],
                "classically_broken": detection["classically_broken"],
                "confidence": detection["confidence"],
                "language": detection["language"],
                "risk_level": _join(risk, "risk_level"),
                "urgency_ratio": _round4(_join(risk, "urgency_ratio")),
                "migration_time_years": _join(risk, "migration_time_years"),
                "shelf_life_years": _join(risk, "shelf_life_years"),
                "threat_horizon_years": _join(risk, "threat_horizon_years"),
                "recommended_algorithm": _join(recommendation, "recommended_algorithm"),
            }
        )

    findings.sort(key=_sort_key)
    return findings


def normalize_cbom(data: dict[str, Any], fixture_root: Path) -> dict[str, Any]:
    """Strip volatile legacy values so the CBOM golden is reproducible.

    ``serialNumber``, ``metadata.timestamp`` and the per-detection ``bom-ref``
    UUIDs change on every run.  ``bom-ref`` becomes a content hash; absolute
    paths become fixture-relative; the target name becomes the fixture basename.
    """
    result = dict(data)
    result.pop("serialNumber", None)

    metadata = dict(result.get("metadata", {}))
    metadata.pop("timestamp", None)
    component = dict(metadata.get("component", {}))
    if "name" in component:
        component["name"] = fixture_root.name
    metadata["component"] = component
    result["metadata"] = metadata

    components: list[dict[str, Any]] = []
    for original in result.get("components", []):
        component = dict(original)
        component.pop("bom-ref", None)

        evidence = dict(component.get("evidence", {}))
        if "occurrences" in evidence:
            evidence["occurrences"] = [
                {
                    **occurrence,
                    "location": _relative_path(
                        occurrence["location"], fixture_root
                    ),
                }
                for occurrence in evidence["occurrences"]
            ]
        if evidence:
            component["evidence"] = evidence

        canonical = json.dumps(component, sort_keys=True, separators=(",", ":"))
        digest = hashlib.sha256(canonical.encode("utf-8")).hexdigest()[:16]
        component["bom-ref"] = f"asset-{digest}"
        components.append(component)

    result["components"] = components
    return result


def _parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", help="Legacy JSON file, or '-' for stdin")
    parser.add_argument(
        "--format",
        choices=("findings", "cbom"),
        default="findings",
        help="Output shape (default: findings)",
    )
    parser.add_argument(
        "--fixture-root",
        required=True,
        type=Path,
        help="Fixture directory used to relativise paths",
    )
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    args = _parse_args(argv)
    if args.input == "-":
        data = json.load(sys.stdin)
    else:
        with open(args.input, encoding="utf-8") as handle:
            data = json.load(handle)

    if args.format == "cbom":
        payload: Any = normalize_cbom(data, args.fixture_root)
    else:
        payload = normalize_findings(data, args.fixture_root)

    json.dump(payload, sys.stdout, indent=2, sort_keys=True)
    sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
