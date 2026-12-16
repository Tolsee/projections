---
section: fixes
---

- **Generated structural rule messages read as sentences** (#1222). A `never` or `only` violation used to put its relationship kind where a verb goes and echo the rule's selectors ("`web` dependencies `billing`: the rule's `from` never reaches the rule's `to`"). It now says the relation with the kind's verb, then the rule's description as the explanation: "`web` depends on `billing` directly (web-skips-billing). The web app reaches billing only through the API." The built-in extractors' kinds have verbs; any other kind is named ("is related to `b` by `wires`"). `projections enforce`, SARIF, the Inspector, the VS Code extension and Problems all show the same message. Exceptions and fingerprints are unchanged, since they match on keys, never on messages.
