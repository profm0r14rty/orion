# Rules reference

A rule is one TOML table in a rule pack: a stable `id`, a `name` and `family`, the CycloneDX `asset_type`, the `quantum_vulnerable` and `classically_broken` flags, a threat horizon, lowercase `needles` for the Aho-Corasick prefilter, one or more language-specific `pattern` regexes, a required `recommendation`, and embedded positive and negative tests; IDs use the permanent form `ORION-<FAMILY>-<NNN>`, where `<FAMILY>` is one or more uppercase ASCII letters or digits and `<NNN>` is exactly three digits, and an ID is never reused or renumbered even when a rule is retired or its meaning changes. The tables below are generated from the embedded rule set in this build; each family has a heading, and each row gives the rule ID, name, languages, quantum and classical status, and NIST target.

{{rules}}
