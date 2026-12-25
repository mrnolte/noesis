---
title: "Punning"
description: "One IRI declared as entities of several kinds."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

One IRI declared as entities of several kinds.

- Severity: Weak warning
- Group: Entities
- ID: `owl.punning`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"owl.punning" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
