---
title: "Deprecated entity in use"
description: "An entity marked owl:deprecated used in an axiom."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An entity marked owl:deprecated used in an axiom.

- Severity: Warning
- Group: Entities
- ID: `owl.deprecated-usage`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"owl.deprecated-usage" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
