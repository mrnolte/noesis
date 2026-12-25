---
title: "Unused prefix"
description: "A prefix no IRI of the document starts with."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A prefix no IRI of the document starts with.

- Severity: Warning
- Group: Prefixes
- ID: `prefix.unused`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"prefix.unused" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
