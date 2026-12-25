---
title: "Outside OWL 2 DL"
description: "An axiom, or a use of an IRI, that OWL 2 DL does not allow."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An axiom, or a use of an IRI, that OWL 2 DL does not allow.

- Severity: Warning
- Group: Language
- ID: `owl.profile-violation`

## Why It Matters

DL reasoners only accept OWL 2 DL; outside it, reasoning is undecidable and most tools treat the ontology as OWL 2 Full.

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"owl.profile-violation" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
