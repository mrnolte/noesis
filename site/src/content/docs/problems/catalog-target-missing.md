---
title: "Missing catalog target"
description: "A catalog entry whose file does not exist."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A catalog entry whose file does not exist.

- Severity: Error
- Group: Catalogs
- ID: `catalog.target-missing`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"catalog.target-missing" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
