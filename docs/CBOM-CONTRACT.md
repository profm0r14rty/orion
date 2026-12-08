# Orion CBOM contract

Status of this document: contract for Orion 0.x. It records exactly what the
current legacy ECDAT exporter emits, then states the deliberate deltas Orion
takes from it. Where a value cannot be verified from the sources listed below,
the document says so explicitly instead of guessing.

Sources used:

- `legacy/ecdat_core/cbom_export.py` — the legacy exporter.
- `legacy/ecdat_core/tests/test_cbom_schema.py` — official CycloneDX 1.6
  schema validation and enum checks.
- `tests/golden/demo_repo.legacy-cbom.json` — the normalized legacy golden.
  It is not a live capture: `scripts/parity/normalize.py:110-152` removes
  `serialNumber` and `metadata.timestamp` and replaces live `bom-ref` UUIDs
  with `asset-<sha256[:16]>` values. It therefore verifies component shape,
  properties, primitive values and omission rules, not live identifier shape.
- `CONVENTIONS.md:19-20` — Orion's output and determinism rules.

Orion has no exporter implementation yet (`crates/orion-scan-core/src/lib.rs`
is still the crate stub), so statements about Orion output below are
requirements for the implementation, not observations of running code.

## 1. Envelope

The legacy BOM is built as a single dictionary in
`legacy/ecdat_core/cbom_export.py:89-111`:

- `bomFormat`: the string `"CycloneDX"`
  (`legacy/ecdat_core/cbom_export.py:90`).
- `specVersion`: the string `"1.6"`
  (`legacy/ecdat_core/cbom_export.py:91`). The vendored official schema is
  asserted to be CycloneDX 1.6 in
  `legacy/ecdat_core/tests/test_cbom_schema.py:83-91`.
- `serialNumber`: `urn:uuid:<uuid4>`, a fresh random UUID4 on every export
  (`legacy/ecdat_core/cbom_export.py:92`). The format is `urn:uuid:` followed
  by a canonical 8-4-4-4-12 UUID
  (`legacy/ecdat_core/tests/test_cbom_export.py:189-198`).
- `version`: the integer `1`
  (`legacy/ecdat_core/cbom_export.py:93`).
- `metadata.timestamp`: `scan_result.scanned_at` verbatim
  (`legacy/ecdat_core/cbom_export.py:95`). The legacy CLI fills this with
  `datetime.now(timezone.utc).isoformat()`
  (`legacy/ecdat_core/cli.py:176`), i.e. a wall-clock RFC 3339 timestamp.
- `metadata.tools.components`: one entry with `type: "application"`, name
  `_TOOL_NAME` (`"ECDAT"`) and version `_TOOL_VERSION` (`"0.1.0"`)
  (`legacy/ecdat_core/cbom_export.py:96-104`, constants at
  `legacy/ecdat_core/cbom_export.py:22-23`).
- `metadata.component`: one object with `type: "application"` and `name`
  equal to `scan_result.target` (`legacy/ecdat_core/cbom_export.py:105-108`).
- `components`: one component per detection, in detection order
  (`legacy/ecdat_core/cbom_export.py:84-87` and
  `legacy/ecdat_core/cbom_export.py:110`).

The legacy exporter emits no `metadata.properties`, no `dependencies`, no
`vulnerabilities` and no compositions. This contract does not add top-level
sections beyond this envelope.

## 2. Component mapping

Every legacy detection becomes exactly one `cryptographic-asset` component
(`legacy/ecdat_core/cbom_export.py:190-250`). The table lists every leaf field
the component emits.

| Emitted JSON field | Source field in legacy | Legacy read at |
| --- | --- | --- |
| `type` | Constant `"cryptographic-asset"` | `legacy/ecdat_core/cbom_export.py:240` |
| `bom-ref` | `detection.id` (random UUID4 by default in live output) | `legacy/ecdat_core/cbom_export.py:241`; default id at `legacy/ecdat_core/models.py:48-51` |
| `name` | `detection.algorithm_family` | `legacy/ecdat_core/cbom_export.py:242` |
| `cryptoProperties.assetType` | `detection.asset_type` | `legacy/ecdat_core/cbom_export.py:210` |
| `cryptoProperties.algorithmProperties.primitive` | `_classify_primitive(detection.algorithm_family)`, with `"unknown"` when no keyword matches | `legacy/ecdat_core/cbom_export.py:213`, `legacy/ecdat_core/cbom_export.py:218` |
| `cryptoProperties.algorithmProperties.parameterSetIdentifier` | `str(detection.key_size_bits)` when `key_size_bits` is not `None`; omitted otherwise | `legacy/ecdat_core/cbom_export.py:219-220` |
| `evidence.occurrences[0].location` | `detection.file_path` verbatim | `legacy/ecdat_core/cbom_export.py:244-248` |
| `evidence.occurrences[0].line` | `detection.line_number` | `legacy/ecdat_core/cbom_export.py:244-248` |
| `properties[name="ecdat:quantumVulnerable"].value` | `"true"` when `detection.quantum_vulnerable`, else `"false"` | `legacy/ecdat_core/cbom_export.py:225-228` |
| `properties[name="ecdat:classicallyBroken"].value` | `"true"` when `detection.classically_broken`, else `"false"` | `legacy/ecdat_core/cbom_export.py:229-232` |
| `properties[name="ecdat:riskLevel"].value` | `ra.risk_level`, where `ra = risk_lookup.get(detection.id)`; empty string when absent | `legacy/ecdat_core/cbom_export.py:206`, `legacy/ecdat_core/cbom_export.py:233` |
| `properties[name="ecdat:confidence"].value` | `str(detection.confidence)` | `legacy/ecdat_core/cbom_export.py:234` |
| `properties[name="ecdat:recommendedAlgorithm"].value` | `rec.recommended_algorithm`, where `rec = rec_lookup.get(detection.id)`; empty string when absent | `legacy/ecdat_core/cbom_export.py:207`, `legacy/ecdat_core/cbom_export.py:235` |
| `properties[name="ecdat:fipsReference"].value` | `rec.fips_reference`; empty string when absent | `legacy/ecdat_core/cbom_export.py:207`, `legacy/ecdat_core/cbom_export.py:236` |

Notes:

- `cryptoProperties.algorithmProperties` exists only when
  `detection.asset_type == "algorithm"`
  (`legacy/ecdat_core/cbom_export.py:211-221`). Certificate, protocol and
  related-crypto-material detections have `cryptoProperties.assetType` only.
- There is no occurrence aggregation: each component carries exactly one
  occurrence object (`legacy/ecdat_core/cbom_export.py:244-248`), even when
  several detections share a file and family.
- Live legacy `bom-ref` values are UUID4s. The golden's `asset-<hash>` values
  are invented by the normalizer
  (`scripts/parity/normalize.py:128-149`), not emitted by the legacy exporter.
- `ecdat:riskLevel`, `ecdat:recommendedAlgorithm` and `ecdat:fipsReference`
  fall back to the empty string when the joined record is missing
  (`legacy/ecdat_core/cbom_export.py:233-236`); the other three properties are
  always computed from the detection.

## 3. Enumerations

### 3.1 `assetType`

`detection.asset_type` is a Python `Literal` restricted to the four official
values (`legacy/ecdat_core/models.py:39`) and is copied unchanged into
`cryptoProperties.assetType` (`legacy/ecdat_core/cbom_export.py:210`).

| Emitted value | Source and legacy read |
| --- | --- |
| `algorithm`, `certificate`, `protocol`, `related-crypto-material` | `detection.asset_type`; declared at `legacy/ecdat_core/models.py:39`, emitted at `legacy/ecdat_core/cbom_export.py:210`, official schema enum asserted at `legacy/ecdat_core/tests/test_cbom_schema.py:92-100` |

### 3.2 `algorithmProperties.primitive`

`_classify_primitive` lowercases `detection.algorithm_family` and returns the
primitive of the **first** rule whose keyword is a substring of the family
(`legacy/ecdat_core/cbom_export.py:171-187`). Matching is therefore
case-insensitive substring matching in list order, not exact family equality.
The ordered rule list is
`legacy/ecdat_core/cbom_export.py:35-56`.

| `algorithm_family` substring | Emitted `primitive` | Legacy read at |
| --- | --- | --- |
| `sign` | `signature` | `legacy/ecdat_core/cbom_export.py:36` |
| `dsa` | `signature` | `legacy/ecdat_core/cbom_export.py:37` |
| `ecdsa` | `signature` | `legacy/ecdat_core/cbom_export.py:38` |
| `sha` | `hash` | `legacy/ecdat_core/cbom_export.py:39` |
| `md5` | `hash` | `legacy/ecdat_core/cbom_export.py:40` |
| `hash` | `hash` | `legacy/ecdat_core/cbom_export.py:41` |
| `aes` | `block-cipher` | `legacy/ecdat_core/cbom_export.py:42` |
| `des` | `block-cipher` | `legacy/ecdat_core/cbom_export.py:43` |
| `blowfish` | `block-cipher` | `legacy/ecdat_core/cbom_export.py:44` |
| `cast` | `block-cipher` | `legacy/ecdat_core/cbom_export.py:45` |
| `idea` | `block-cipher` | `legacy/ecdat_core/cbom_export.py:46` |
| `rc4` | `block-cipher` | `legacy/ecdat_core/cbom_export.py:47` |
| `chacha` | `block-cipher` | `legacy/ecdat_core/cbom_export.py:48` |
| `salsa` | `block-cipher` | `legacy/ecdat_core/cbom_export.py:49` |
| `rsa` | `pke` | `legacy/ecdat_core/cbom_export.py:50` |
| `dh` | `key-agree` | `legacy/ecdat_core/cbom_export.py:51` |
| `ecdh` | `key-agree` | `legacy/ecdat_core/cbom_export.py:52` |
| `key-agreement` | `key-agree` | `legacy/ecdat_core/cbom_export.py:53` |
| `key-exchange` | `key-agree` | `legacy/ecdat_core/cbom_export.py:54` |
| `kem` | `kem` | `legacy/ecdat_core/cbom_export.py:55` |
| No keyword matches | `unknown` | `legacy/ecdat_core/cbom_export.py:218` |

The emitted values are members of the official CycloneDX 1.6
`algorithmProperties.primitive` enum; the schema uses `key-agree`, never
`key-agreement` (verified in
`crates/orion-scan-core/schemas/bom-1.6.schema.json` and asserted by
`legacy/ecdat_core/tests/test_cbom_schema.py:144-155`). Unclassifiable
families become `"unknown"`, never `null` and never an omitted key
(`legacy/ecdat_core/cbom_export.py:214-218`).

### 3.3 `parameterSetIdentifier`

| Condition | Emitted value | Legacy read at |
| --- | --- | --- |
| `asset_type != "algorithm"` | No `algorithmProperties` object at all, therefore no `parameterSetIdentifier` | `legacy/ecdat_core/cbom_export.py:211-221` |
| `asset_type == "algorithm"` and `key_size_bits is not None` | JSON string `str(key_size_bits)`, for example `"256"` or `"2048"` | `legacy/ecdat_core/cbom_export.py:219-220` |
| `asset_type == "algorithm"` and `key_size_bits is None` | Key is omitted entirely; it is never JSON `null` | `legacy/ecdat_core/cbom_export.py:219-220`; asserted at `legacy/ecdat_core/tests/test_cbom_export.py:340-346` |

The official schema types `parameterSetIdentifier` as a string, not a number
and not nullable
(`crates/orion-scan-core/schemas/bom-1.6.schema.json`). The golden shows the
same rule: AES has `"parameterSetIdentifier": "256"` while DES and ML-KEM have
no such key (`tests/golden/demo_repo.legacy-cbom.json:233`,
`tests/golden/demo_repo.legacy-cbom.json:7-10` and
`tests/golden/demo_repo.legacy-cbom.json:415-417`).

## 4. Properties

The legacy exporter emits exactly six property objects per component, always
as JSON strings, in this array order: `quantumVulnerable`, `classicallyBroken`,
`riskLevel`, `confidence`, `recommendedAlgorithm`, `fipsReference`
(`legacy/ecdat_core/cbom_export.py:224-237`). There are no other property
names. Boolean values are lowercase strings, never JSON booleans
(`legacy/ecdat_core/tests/test_cbom_export.py:253-263`,
`legacy/ecdat_core/tests/test_cbom_schema.py:135-141`). The table uses this
contract's canonical order, which differs from the legacy array order above;
Orion mirrors all six under the `orion:` prefix.

| Legacy `ecdat:` property | Value format and legacy read | Orion `orion:` property |
| --- | --- | --- |
| `ecdat:riskLevel` | JSON string: one of `critical`, `high`, `medium`, `low`, `quantum-safe`, or `""` when no risk assessment is joined; `ra.risk_level` at `legacy/ecdat_core/cbom_export.py:233` | `orion:riskLevel` |
| `ecdat:quantumVulnerable` | JSON string `"true"` or `"false"` (lowercase), from the boolean at `legacy/ecdat_core/cbom_export.py:226-228` | `orion:quantumVulnerable` |
| `ecdat:classicallyBroken` | JSON string `"true"` or `"false"` (lowercase), from the boolean at `legacy/ecdat_core/cbom_export.py:230-232` | `orion:classicallyBroken` |
| `ecdat:confidence` | JSON string produced by Python `str()` on the float, for example `"1.0"` or `"0.6"`, at `legacy/ecdat_core/cbom_export.py:234` | `orion:confidence` |
| `ecdat:recommendedAlgorithm` | JSON string, or `""` when no recommendation is joined; `rec.recommended_algorithm` at `legacy/ecdat_core/cbom_export.py:235` | `orion:recommendedAlgorithm` |
| `ecdat:fipsReference` | JSON string, or `""` when no recommendation is joined; `rec.fips_reference` at `legacy/ecdat_core/cbom_export.py:236` | `orion:fipsReference` |

Orion always emits the six `orion:` properties. With
`--compat ecdat`, it additionally emits the six `ecdat:` properties with
values identical to their `orion:` counterparts. The `orion:` names are the
ones Argus should read; the `ecdat:` names exist for legacy parity during 0.x.

## 5. Compat rule

- `--compat ecdat` is **on by default during 0.x**. In that mode Orion emits
  both prefixes for every one of the six properties: `orion:<name>` and
  `ecdat:<name>` with the same value. The two representations must not
  diverge; they are mirrors of one internal value, not independently
  calculated fields.
- The `orion:` set is always emitted, whether compat is on or off. Compat only
  adds the `ecdat:` mirrors.
- Turning compat off by default, removing the flag, renaming a legacy
  property, or changing a legacy property's value is a breaking output change.
  It requires a CHANGELOG entry and explicit Argus sign-off before it lands.
  This is the rule in `CONVENTIONS.md:19`.
- Argus must therefore tolerate both shapes during 0.x: six properties when
  compat is off, twelve when it is on. It must never require an `ecdat:` name
  when an `orion:` name with the same value is present, and it must not infer
  different semantics from the two prefixes.

## 6. Determinism

Orion's output is deterministic per `CONVENTIONS.md:20`:

- **Component order**: sorted by `(path, line, rule id)`. Legacy detection
  order is not used.
- **`bom-ref`**: equal to the finding id: `orf_` followed by 16 hex
  characters. The id is a content hash of the finding's stable identity, not a
  random UUID, database row id or scan counter. The same finding at the same
  scan-root-relative path and line therefore gets the same `bom-ref` across
  runs.
- **`serialNumber`**: `urn:uuid:` followed by a UUIDv5 computed over the
  sorted finding ids. The same set of finding ids yields the same serial
  number; a changed finding set changes it. The sort makes the serial
  independent of component emission order.
- **Only `metadata.timestamp` varies** between otherwise identical runs. No
  other timestamp, random UUID, wall-clock value, temporary path or scan
  duration may appear in a payload.
- **`SOURCE_DATE_EPOCH` overrides `metadata.timestamp`** for reproducible
  tests and builds. When set, it supplies the timestamp instant; without it,
  the timestamp is the scan time.
- JSON serialization must be stable for the same inputs: no host-dependent map
  iteration, no locale-dependent float rendering and no machine-specific
  paths.

**UNVERIFIED** — the exact hash function and canonical byte sequence behind the 16 hex characters in `orf_` ids are not defined in any current source file; `crates/orion-scan-core/src/lib.rs` is still a stub.

**UNVERIFIED** — the UUIDv5 namespace UUID and exact string encoding of the sorted finding ids are not stated in the read sources; freeze both before Argus relies on serial equality across releases.

**UNVERIFIED** — the `SOURCE_DATE_EPOCH` parser and timestamp rendering (`Z` versus `+00:00`) are requirements only; no Orion exporter code exists yet to confirm them.

## 7. Deliberate deltas from legacy

These are the intended differences from the legacy exporter. Everything not
listed here is meant to match legacy field-for-field in value and shape,
subject to the compat rule in section 5 and the unverified items below.

1. **Finding identifier.** Legacy `bom-ref` is `detection.id`
   (`legacy/ecdat_core/cbom_export.py:241`), which defaults to a random UUID4
   (`legacy/ecdat_core/models.py:48-51`). Orion emits a deterministic
   content-derived finding id, `orf_` plus 16 hex characters, and uses it as
   `bom-ref`.
2. **Serial number.** Legacy `serialNumber` is a fresh random UUID4 on every
   export (`legacy/ecdat_core/cbom_export.py:92`). Orion emits a UUIDv5 over
   the sorted finding ids, so the same finding set produces the same serial.
3. **Component ordering.** Legacy iterates `scan_result.detections` in scan
   order (`legacy/ecdat_core/cbom_export.py:84-87`). Orion sorts components by
   `(path, line, rule id)`.
4. **Timestamp control.** Legacy writes the scan-time wall clock
   (`legacy/ecdat_core/cli.py:176`,
   `legacy/ecdat_core/cbom_export.py:95`) with no override. Orion keeps
   `metadata.timestamp` as the only volatile field but allows
   `SOURCE_DATE_EPOCH` to replace it for reproducible output.
5. **Paths.** Legacy copies `detection.file_path` verbatim
   (`legacy/ecdat_core/cbom_export.py:246`); local scans resolve the target
   first (`legacy/ecdat_core/cli.py:111`) and the golden normalizer has to
   strip absolute paths (`scripts/parity/normalize.py:113-115`). Orion emits
   scan-root-relative paths using forward slashes
   (`CONVENTIONS.md:21`), including on Windows.
6. **Property prefixes.** Legacy emits only the six `ecdat:` properties
   (`legacy/ecdat_core/cbom_export.py:224-237`). Orion always emits the six
   `orion:` properties and, with the default-on `--compat ecdat`, also emits
   the six `ecdat:` mirrors with identical values.
7. **Tool identity.** Legacy hard-codes the tool component as `ECDAT` version
   `0.1.0` (`legacy/ecdat_core/cbom_export.py:22-23`,
   `legacy/ecdat_core/cbom_export.py:96-104`). Orion identifies itself in
   `metadata.tools.components[0]` rather than claiming to be ECDAT.

**UNVERIFIED** — the exact `metadata.tools.components[0].name` and `version` strings for Orion are not in the code yet; the crate version currently lives only in package metadata.

**UNVERIFIED** — whether Orion's `metadata.component.name` keeps legacy's verbatim `scan_result.target` (`legacy/ecdat_core/cbom_export.py:107`) or uses a scan-root basename is not specified in the read sources; the golden normalizer rewrites it to the fixture basename (`scripts/parity/normalize.py:122-125`), so the golden cannot settle it.

## 8. What Argus ingest can rely on

- The payload is a valid CycloneDX 1.6 BOM. Every finding is one component of
  type `cryptographic-asset`; nonexistent or mistyped component types are
  bugs.
- `bom-ref` is stable and content-derived, matching `orf_` plus 16 hex
  characters. It can be used to join the same finding across scans of the same
  tree when the relative path, line and rule identity are unchanged. It is not
  a database id and not a UUID.
- `serialNumber` is deterministic for a given finding set: a UUIDv5 over the
  sorted finding ids, not a random value. Scans with the same finding set
  produce the same serial.
- Components arrive sorted by `(path, line, rule id)`. Ingest does not need to
  sort to get a stable order, and two runs over the same tree produce the same
  order.
- Exactly six `orion:` property names are always present:
  `orion:riskLevel`, `orion:quantumVulnerable`, `orion:classicallyBroken`,
  `orion:confidence`, `orion:recommendedAlgorithm`, `orion:fipsReference`.
  During 0.x with compat on, the same six names also appear under `ecdat:`
  with identical values.
- All property values are JSON strings. Booleans are `"true"` and `"false"`,
  lowercase; do not expect JSON `true` or `false`.
- `riskLevel` is one of `critical`, `high`, `medium`, `low`,
  `quantum-safe`, or the empty string when the legacy join had no assessment.
  `recommendedAlgorithm` and `fipsReference` use the empty string when absent.
- `cryptoProperties.assetType` is one of `algorithm`, `certificate`,
  `protocol`, `related-crypto-material`. `algorithmProperties` is present only
  for `algorithm`.
- `primitive` is an official CycloneDX enum member and is `"unknown"` when the
  legacy keyword classifier cannot classify the family. Argus should treat
  `"unknown"` as unclassified, not as an error.
- `parameterSetIdentifier` is a string when a key size is known and is absent
  when it is not. It is never `null` and never a JSON number.
- Occurrence paths are scan-root-relative with forward slashes, so Argus can
  join findings across machines without rewriting host prefixes.
- `metadata.timestamp` is the only volatile field. For byte-for-byte
  reproducible ingest tests, set `SOURCE_DATE_EPOCH`; otherwise treat it as
  the scan time.
- The `ecdat:` compat names are a 0.x bridge, not a permanent interface.
  Removing them will be announced in the CHANGELOG and requires Argus
  sign-off, so Argus should prefer `orion:` names and keep the `ecdat:`
  fallback only as long as compat is present.
- Paths, algorithm names and property values originate in scanned content and
  are attacker-controlled. Argus must treat them as opaque strings and must
  not splice them into HTML, Markdown, SARIF or terminal markup without
  escaping, per `AGENTS.md:25`.
