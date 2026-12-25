---
title: "Shadowed catalog entry"
description: "A catalog entry an earlier one makes unused."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A catalog entry an earlier one makes unused.

- Severity: Weak warning
- Group: Catalogs
- ID: `catalog.shadowed`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"catalog.shadowed" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
