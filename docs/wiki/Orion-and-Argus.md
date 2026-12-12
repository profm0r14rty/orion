# Orion and Argus

Orion is the free, open-source scanner. Argus is Meridian Labs' commercial scanner, and it adds the features that need history, planning and a team. Both share the local scan and risk model; Orion is a complete standalone tool, not a trial.

## The free line

| Capability | Orion (free) | Argus (commercial) |
| --- | :---: | :---: |
| Local scan | Yes | Yes |
| Mosca risk scoring | Yes | Yes |
| NIST post-quantum targets | Yes | Yes |
| All output formats | Yes | Yes |
| CI gate | Yes | Yes |
| History and drift | — | Yes |
| Remediation plans | — | Yes |
| Multi-repo and teams | — | Yes |
| Compliance packs | — | Yes |

## No licence checks

Orion contains no licence checks and no paid gates. Nothing in the binary reads a key, calls a licence server or disables a feature because a plan is missing. The public `Scanner` trait is the extension point: another product can implement it without this repository growing a feature flag or a capability check.

The only mention of Argus is one optional line at the end of the pretty report on an interactive terminal. Set `ORION_NO_HINTS=1` to remove it. Payload formats and non-interactive runs never print the hint.

If you need history, remediation planning, multi-repo views or compliance packs, Argus is the commercial option. If you need a local scan, a CBOM and a CI gate, Orion does that on its own.

See [Orion and Argus](https://meridian-lab-argus.vercel.app/) for the commercial product, or read the [FAQ](FAQ) for the short answers.
