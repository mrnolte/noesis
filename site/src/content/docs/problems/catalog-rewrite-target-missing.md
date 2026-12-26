---
title: "Missing rewrite folder"
description: "A rewrite rule whose folder does not exist."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A rewrite rule whose folder does not exist.

- Severity: Warning
- Group: Catalogs
- ID: `catalog.rewrite-target-missing`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"catalog.rewrite-target-missing" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
