#!/usr/bin/env python3
"""Convert the legacy ECDAT signature table into Orion TOML rule packs.

The legacy knowledge base is ``legacy/ecdat_core/signatures.json``. This
script is deliberately mechanical: every regex is copied byte for byte, with
one documented exception (the DES negative lookahead, which the Rust ``regex``
crate cannot express). It writes:

* ``crates/orion-scan-core/rules/{asymmetric,signature,hash,symmetric,pqc}.toml``
* ``docs/RULES-MIGRATION.md``

Both outputs are deterministic: running the script twice produces byte-identical
files. Only the Python standard library is used.

Regexes and other strings are emitted as TOML literal strings so backslashes
stay untouched. A literal string cannot contain a single quote, so values that
do contain one (for example ``["']`` in a regex or "Shor's algorithm" in a
recommendation) use the multi-line literal form ``'''...'''`` instead. That is
still a literal string: no escaping happens.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "legacy" / "ecdat_core" / "signatures.json"
RULES_DIR = ROOT / "crates" / "orion-scan-core" / "rules"
DOC = ROOT / "docs" / "RULES-MIGRATION.md"

# Legacy family -> (output file, id family). pqc-kem and pqc-signature share
# both the file and the ORION-PQC counter.
FAMILY_TARGETS: dict[str, tuple[str, str]] = {
    "asymmetric-encryption": ("asymmetric.toml", "ASYM"),
    "signature": ("signature.toml", "SIG"),
    "hash": ("hash.toml", "HASH"),
    "symmetric-encryption": ("symmetric.toml", "SYM"),
    "pqc-kem": ("pqc.toml", "PQC"),
    "pqc-signature": ("pqc.toml", "PQC"),
}

# Legacy language key -> the Orion language keys it expands to. javascript and
# c_cpp are duplicated on purpose; nothing else is duplicated.
LANGUAGE_EXPANSION: dict[str, tuple[str, ...]] = {
    "python": ("python",),
    "javascript": ("javascript", "typescript"),
    "java": ("java",),
    "go": ("go",),
    "c_cpp": ("c", "cpp"),
}

# Hand-chosen lowercase literal fragments. Every pattern of a rule must contain
# at least one of its needles, so the Aho-Corasick prefilter can never discard a
# line the rule would match. The script verifies that invariant below.
NEEDLES: dict[str, list[str]] = {
    "RSA": ["rsa", "jsencrypt", "pkcs1"],
    "DH": ["dh", "hellman"],
    "ECDH": ["ec", "elliptic"],
    "ECDSA": ["ec", "dss", "elliptic"],
    "DSA": ["dsa", "dss"],
    "ECC generic key generation": ["ec", "nid", "elliptic"],
    "MD5": ["md5"],
    "SHA-1": ["sha1", "sha-1"],
    "DES": ["des"],
    "3DES": ["des"],
    "RC4": ["rc4", "arcfour"],
    "AES": ["aes"],
    "ML-KEM": ["kem", "kyber"],
    "ML-DSA": ["dsa", "dilithium"],
    "SLH-DSA": ["dsa", "sphincs", "crypto_sign"],
}

# The one semantic rewrite. The legacy Python regex uses a negative lookahead
# that the Rust regex crate cannot express; it becomes a plain regex plus the
# rule-level exclude_if_followed_by field.
DES_LOOKAHEAD = r"\bDES\b(?![-_])"
DES_REWRITE = r"\bDES\b"
DES_EXCLUDE = "-_"

# Per-rule self-tests. A positive either cites an exact line from
# tests/fixtures (verified below) or is hand-written when the fixture set has no
# occurrence of the algorithm. Negatives are always hand-written.
TESTS: dict[str, list[dict[str, Any]]] = {
    "RSA": [
        {
            "language": "python",
            "code": 'private_key = RSA.generate(1024, b"demo-random-seed")',
            "expect": [{"line": 1, "key_size_bits": 1024}],
            "cite": "tests/fixtures/demo_repo/auth/login.py:21",
        },
        {
            "language": "python",
            "code": 'key = rsa_public_key_from_pem("demo.pem")',
            "expect_none": True,
        },
    ],
    "DH": [
        {
            "language": "go",
            "code": "privKey, err := dh.GenerateKey(Group14)",
            "expect": [{"line": 1}],
            "cite": "tests/fixtures/demo_project/keyexchange/channel.go:26",
        },
        {
            "language": "go",
            "code": "shared := dh.Group14.PublicKey(privKey)",
            "expect_none": True,
        },
    ],
    "ECDH": [
        {
            "language": "javascript",
            "code": 'const { privateKey, publicKey } = crypto.generateKeyPairSync("ec", {',
            "expect": [{"line": 1}],
            "cite": "tests/fixtures/demo_project/tokens/signing.js:19",
        },
        {
            "language": "javascript",
            "code": "const ecPoint = encodePoint(publicKey);",
            "expect_none": True,
        },
    ],
    "ECDSA": [
        {
            "language": "javascript",
            "code": 'const { privateKey, publicKey } = crypto.generateKeyPairSync("ec", {',
            "expect": [{"line": 1}],
            "cite": "tests/fixtures/demo_project/tokens/signing.js:19",
        },
        {
            "language": "javascript",
            "code": 'const ecSigningKey = loadKey("signing.pem");',
            "expect_none": True,
        },
    ],
    "DSA": [
        {
            "language": "python",
            "code": "dsa_key = DSA.generate(512)",
            "expect": [{"line": 1, "key_size_bits": 512}],
            "note": "no DSA occurrence in tests/fixtures; hand-written positive",
        },
        {
            "language": "python",
            "code": 'dsa_key = load_dsa_key("demo.pem")',
            "expect_none": True,
        },
    ],
    "ECC generic key generation": [
        {
            "language": "javascript",
            "code": 'const { privateKey, publicKey } = crypto.generateKeyPairSync("ec", {',
            "expect": [{"line": 1}],
            "cite": "tests/fixtures/demo_project/tokens/signing.js:19",
        },
        {
            "language": "javascript",
            "code": 'const ecCurveName = "prime256v1";',
            "expect_none": True,
        },
    ],
    "MD5": [
        {
            "language": "python",
            "code": 'return hashlib.md5(password.encode("utf-8")).hexdigest()',
            "expect": [{"line": 1}],
            "cite": "tests/fixtures/demo_repo/utils/hasher.py:10",
        },
        {
            "language": "python",
            "code": "md5sum = compute_sha256(data)",
            "expect_none": True,
        },
    ],
    "SHA-1": [
        {
            "language": "go",
            "code": "h := sha1.Sum(derBytes)",
            "expect": [{"line": 1}],
            "cite": "tests/fixtures/demo_project/certs/cert_verify.go:23",
        },
        {
            "language": "go",
            "code": 'sha1Name := "migrate to sha256"',
            "expect_none": True,
        },
    ],
    "DES": [
        {
            "language": "java",
            "code": 'Cipher cipher = Cipher.getInstance("DES");',
            "expect": [{"line": 1}],
            "note": "positive requested by the migration task",
        },
        {
            "language": "java",
            "code": 'Cipher cipher = Cipher.getInstance("DES/ECB/PKCS5Padding");',
            "expect": [{"line": 1}],
            "cite": "tests/fixtures/demo_repo/legacy/cipher.java:18",
        },
        {
            "language": "python",
            "code": 'mode = "DES-CBC"',
            "expect_none": True,
            "note": "exercises the exclude_if_followed_by rewrite",
        },
    ],
    "3DES": [
        {
            "language": "java",
            "code": 'Key key = javax.crypto.SecretKeyFactory.getInstance("DESede")',
            "expect": [{"line": 1}],
            "cite": "tests/fixtures/demo_project/legacy/LegacyCrypto.java:35",
        },
        {
            "language": "java",
            "code": 'String tripleDesName = "3DES";',
            "expect_none": True,
        },
    ],
    "RC4": [
        {
            "language": "python",
            "code": "cipher = ARC4.new(key)",
            "expect": [{"line": 1}],
            "note": "no RC4 occurrence in tests/fixtures; hand-written positive",
        },
        {
            "language": "python",
            "code": "rc4_disabled = True",
            "expect_none": True,
        },
    ],
    "AES": [
        {
            "language": "python",
            "code": "# AES-256 key for card data encryption (32 bytes = 256 bits).",
            "expect": [{"line": 1, "key_size_bits": 256}],
            "cite": "tests/fixtures/demo_project/payments/payment.py:17",
        },
        {
            "language": "python",
            "code": "aesgcm = AESGCM(key)",
            "expect_none": True,
        },
    ],
    "ML-KEM": [
        {
            "language": "python",
            "code": "MLKEM_PARAMETER_SET = 768  # ML-KEM-768",
            "expect": [{"line": 1}],
            "cite": "tests/fixtures/demo_repo/modern/crypto.py:11",
        },
        {
            "language": "python",
            "code": "ml_kem_disabled = True",
            "expect_none": True,
        },
    ],
    "ML-DSA": [
        {
            "language": "python",
            "code": "from ML_DSA import MLDSA65",
            "expect": [{"line": 1}],
            "cite": "tests/fixtures/demo_project/quantum/pqc_utils.py:11",
        },
        {
            "language": "python",
            "code": "mldsa_disabled = True",
            "expect_none": True,
        },
    ],
    "SLH-DSA": [
        {
            "language": "python",
            "code": '_SLHDSA_VARIANT = "SLH-DSA-SHA2-128f"',
            "expect": [{"line": 1}],
            "cite": "tests/fixtures/demo_project/quantum/slh_signer.py:15",
        },
        {
            "language": "python",
            "code": "sphincs_disabled = True",
            "expect_none": True,
        },
    ],
}


def toml_literal(value: str) -> str:
    """Return ``value`` as a TOML literal string.

    Single-line literal strings are used when possible. Values containing a
    single quote use the multi-line literal form, which still copies every byte
    without escaping.
    """
    if "\n" in value or "\r" in value:
        raise ValueError(f"newlines are not supported in TOML literals: {value!r}")
    if value.startswith("'") or value.endswith("'"):
        raise ValueError(f"value starts or ends with a quote: {value!r}")
    if "'''" in value:
        raise ValueError(f"value contains a triple quote: {value!r}")
    if "'" not in value:
        return f"'{value}'"
    return f"'''{value}'''"


def toml_array(values: list[str]) -> str:
    """Return a TOML array of literal strings."""
    return "[" + ", ".join(toml_literal(value) for value in values) + "]"


def load_signatures() -> list[dict[str, Any]]:
    """Load the legacy table and validate the assumptions of this script."""
    raw = json.loads(SOURCE.read_text(encoding="utf-8"))
    if not isinstance(raw, list):
        raise ValueError("signatures.json must be a JSON array")

    names = [entry.get("name") for entry in raw]
    if len(names) != len(set(names)):
        raise ValueError("duplicate legacy rule names are not supported")

    for entry in raw:
        name = entry["name"]
        if name not in NEEDLES:
            raise ValueError(f"missing hand-chosen needles for {name!r}")
        if name not in TESTS:
            raise ValueError(f"missing self-tests for {name!r}")
        family = entry["family"]
        if family not in FAMILY_TARGETS:
            raise ValueError(f"unknown family {family!r} in {name!r}")
        for legacy_language in entry["patterns"]:
            if legacy_language not in LANGUAGE_EXPANSION:
                raise ValueError(
                    f"unknown legacy language {legacy_language!r} in {name!r}"
                )

        needles = NEEDLES[name]
        if not needles or any(not needle or needle != needle.lower() for needle in needles):
            raise ValueError(f"needles for {name!r} must be non-empty lowercase")
        for patterns in entry["patterns"].values():
            for pattern in patterns:
                lowered = pattern.lower()
                if not any(needle in lowered for needle in needles):
                    raise ValueError(
                        f"no needle for {name!r} appears in pattern {pattern!r}"
                    )

    return raw


def expanded_patterns(entry: dict[str, Any]) -> list[tuple[str, str]]:
    """Return ``(orion language, regex)`` pairs in deterministic order."""
    expanded: list[tuple[str, str]] = []
    for legacy_language, patterns in entry["patterns"].items():
        for language in LANGUAGE_EXPANSION[legacy_language]:
            for pattern in patterns:
                if entry["name"] == "DES" and pattern == DES_LOOKAHEAD:
                    expanded.append((language, DES_REWRITE))
                else:
                    expanded.append((language, pattern))
    return expanded


def expected_counts(entry: dict[str, Any]) -> tuple[int, int]:
    """Return ``(old pattern count, new pattern count)`` for one rule."""
    old = sum(len(patterns) for patterns in entry["patterns"].values())
    new = len(expanded_patterns(entry))
    return old, new


def render_rule(entry: dict[str, Any], rule_id: str) -> list[str]:
    """Render one ``[[rule]]`` block."""
    name = entry["name"]
    lines: list[str] = []
    lines.append("[[rule]]")
    lines.append(f"id = {toml_literal(rule_id)}")
    lines.append(f"name = {toml_literal(name)}")
    lines.append(f"family = {toml_literal(entry['family'])}")
    lines.append('asset_type = "algorithm"')
    lines.append(f"quantum_vulnerable = {str(entry['quantum_vulnerable']).lower()}")
    lines.append(f"classically_broken = {str(entry['classically_broken']).lower()}")
    lines.append(f"threat_horizon_years = {int(entry['threat_horizon_years_default'])}")
    if entry.get("min_quantum_safe_key_bits") is not None:
        lines.append(
            f"min_quantum_safe_key_bits = {int(entry['min_quantum_safe_key_bits'])}"
        )
    lines.append(f"needles = {toml_array(NEEDLES[name])}")
    if name == "DES":
        lines.append(f"exclude_if_followed_by = {toml_literal(DES_EXCLUDE)}")
    if entry.get("key_size_pattern") is not None:
        lines.append(f"key_size_regex = {toml_literal(entry['key_size_pattern'])}")
    lines.append("")

    for language, pattern in expanded_patterns(entry):
        lines.append("[[rule.pattern]]")
        lines.append(f"language = {toml_literal(language)}")
        lines.append(f"regex = {toml_literal(pattern)}")
        lines.append("")

    recommendation = entry["pqc_recommendation"]
    lines.append("[rule.recommendation]")
    for field in (
        "algorithm",
        "fips_reference",
        "rationale",
        "latency_note",
        "migration_note",
    ):
        lines.append(f"{field} = {toml_literal(recommendation[field])}")
    lines.append("")

    for test in TESTS[name]:
        if "cite" in test:
            lines.append(f"# {test['cite']}")
        elif "note" in test:
            lines.append(f"# {test['note']}")
        lines.append("[[rule.test]]")
        lines.append(f"language = {toml_literal(test['language'])}")
        lines.append(f"code = {toml_literal(test['code'])}")
        if test.get("expect_none"):
            lines.append("expect_none = true")
        else:
            expected = ", ".join(
                f"line = {item['line']}"
                + (
                    f", key_size_bits = {item['key_size_bits']}"
                    if "key_size_bits" in item
                    else ""
                )
                for item in test["expect"]
            )
            lines.append(f"expect = [{{ {expected} }}]")
        lines.append("")

    # Keep the block readable and stable: exactly one blank line between
    # top-level tables, and no trailing blank lines inside the block.
    while lines and lines[-1] == "":
        lines.pop()
    return lines


def render_file(entries: list[tuple[dict[str, Any], str]]) -> str:
    """Render a whole rule file."""
    lines = [
        "# Generated by scripts/convert_signatures.py from",
        "# legacy/ecdat_core/signatures.json. Do not edit by hand.",
        "# Regexes are copied byte for byte; see docs/RULES-MIGRATION.md.",
        "",
    ]
    for index, (entry, rule_id) in enumerate(entries):
        if index:
            lines.append("")
        lines.extend(render_rule(entry, rule_id))
    return "\n".join(lines) + "\n"


def verify_fixture_citations() -> None:
    """Check that every cited positive is an exact fixture substring."""
    for name, tests in TESTS.items():
        for test in tests:
            cite = test.get("cite")
            if cite is None:
                continue
            path_text, _, line_text = cite.partition(":")
            path = ROOT / path_text
            if not path.is_file():
                raise ValueError(f"{name}: cited fixture {path_text} does not exist")
            content = path.read_text(encoding="utf-8")
            if test["code"] not in content:
                raise ValueError(
                    f"{name}: positive is not an exact substring of {cite}: "
                    f"{test['code']!r}"
                )
            if line_text:
                lines = content.splitlines()
                line_number = int(line_text)
                if line_number < 1 or line_number > len(lines):
                    raise ValueError(f"{name}: {cite} is out of range")
                if test["code"] not in lines[line_number - 1]:
                    raise ValueError(
                        f"{name}: positive is not on line {line_text} of {path_text}"
                    )


def build_rules() -> tuple[dict[str, str], list[dict[str, Any]]]:
    """Build every rule file and the metadata used by the migration doc."""
    signatures = load_signatures()
    counters: dict[str, int] = {}
    files: dict[str, list[tuple[dict[str, Any], str]]] = {}
    metadata: list[dict[str, Any]] = []

    for entry in signatures:
        filename, prefix = FAMILY_TARGETS[entry["family"]]
        counters[prefix] = counters.get(prefix, 0) + 1
        rule_id = f"ORION-{prefix}-{counters[prefix]:03d}"
        files.setdefault(filename, []).append((entry, rule_id))
        old_count, new_count = expected_counts(entry)
        metadata.append(
            {
                "name": entry["name"],
                "id": rule_id,
                "file": filename,
                "old": old_count,
                "new": new_count,
            }
        )

    rendered = {
        filename: render_file(entries) for filename, entries in files.items()
    }
    return rendered, metadata


def render_doc(metadata: list[dict[str, Any]]) -> str:
    """Render docs/RULES-MIGRATION.md from the conversion metadata."""
    lines = [
        "# Rule migration from the legacy ECDAT signature table",
        "",
        "Generated by `scripts/convert_signatures.py` from",
        "`legacy/ecdat_core/signatures.json`. Do not edit by hand.",
        "",
        "## Oracle",
        "",
        "`tests/golden/signatures.legacy.json` is a byte-for-byte copy of the",
        "legacy table. It is the oracle used by",
        "`crates/orion-scan-core/tests/rules_embedded.rs`, which checks that every",
        "legacy pattern (except the documented DES rewrite) exists verbatim in the",
        "new rule pack for the mapped languages.",
        "",
        "## Family mapping",
        "",
        "- `asymmetric-encryption` -> `asymmetric.toml`",
        "- `signature` -> `signature.toml`",
        "- `hash` -> `hash.toml`",
        "- `symmetric-encryption` -> `symmetric.toml`",
        "- `pqc-kem` and `pqc-signature` -> `pqc.toml`",
        "",
        "## Rule table",
        "",
        "| Legacy name | New ID | File | Old patterns | New patterns |",
        "| --- | --- | --- | ---: | ---: |",
    ]
    for row in metadata:
        lines.append(
            f"| {row['name']} | {row['id']} | {row['file']} | "
            f"{row['old']} | {row['new']} |"
        )

    old_total = sum(row["old"] for row in metadata)
    new_total = sum(row["new"] for row in metadata)
    lines.extend(
        [
            "",
            f"Totals: {old_total} legacy patterns, {new_total} emitted patterns.",
            "",
            "The new count is larger only because of language expansion: every",
            "legacy `javascript` pattern is emitted once for `javascript` and once",
            "for `typescript`, and every legacy `c_cpp` pattern is emitted once for",
            "`c` and once for `cpp`. No pattern is added, removed or rewritten",
            "beyond that duplication.",
            "",
            "Strings are emitted as TOML literal strings so backslashes are never",
            "reinterpreted. Values that contain a single quote (for example the",
            "`[\"']` character class or \"Shor's algorithm\") use the multi-line",
            "literal form `'''...'''`, which is still a literal string.",
            "",
            "## The only regex rewrite",
            "",
            "The legacy DES rule contains the Python-only negative lookahead",
            "`\\bDES\\b(?![-_])`. The Rust `regex` crate has no lookaround, so the",
            "pattern becomes `\\bDES\\b` with the rule-level field",
            '`exclude_if_followed_by = "-_"`. This is the only semantic rewrite;',
            "every other regex is copied byte for byte.",
            "",
            "## Needles",
            "",
        ]
    )
    for row in metadata:
        needles = ", ".join(f"`{needle}`" for needle in NEEDLES[row["name"]])
        lines.append(f"- `{row['id']}`: {needles}")

    lines.extend(
        [
            "",
            "Needles are hand-chosen lowercase literal fragments. Every pattern of",
            "a rule contains at least one of that rule's needles, so the",
            "Aho-Corasick prefilter can never discard a line the rule would match.",
            "",
            "## Tests",
            "",
            "Every rule carries at least one positive and one negative",
            "`[[rule.test]]`. Positives marked with a fixture path are exact",
            "substrings of that line in `tests/fixtures/`. DSA and RC4 have no",
            "occurrence in the current fixture set, so their positives are",
            "hand-written and marked as such. DES carries both the explicitly",
            "requested `Cipher.getInstance(\"DES\")` positive and a fixture-derived",
            "positive; its negative is `DES-CBC`, which exercises the",
            "`exclude_if_followed_by` rewrite.",
            "",
        ]
    )
    for row in metadata:
        positives = [test for test in TESTS[row["name"]] if not test.get("expect_none")]
        sources: list[str] = []
        for test in positives:
            if "cite" in test:
                sources.append(f"`{test['cite']}`")
            elif "note" in test:
                sources.append(test["note"])
        lines.append(f"- `{row['id']}`: {'; '.join(sources)}")

    lines.append("")
    return "\n".join(lines)


def main() -> int:
    """Generate every rule file and the migration document."""
    verify_fixture_citations()
    rendered, metadata = build_rules()

    RULES_DIR.mkdir(parents=True, exist_ok=True)
    for filename, content in sorted(rendered.items()):
        (RULES_DIR / filename).write_text(content, encoding="utf-8")

    DOC.write_text(render_doc(metadata), encoding="utf-8")

    print(
        f"wrote {len(rendered)} rule files and {DOC.relative_to(ROOT)} "
        f"({len(metadata)} rules)",
        file=sys.stderr,
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
