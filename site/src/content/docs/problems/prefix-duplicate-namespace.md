---
title: "Duplicate namespace"
description: "Two prefixes of a document with the same namespace."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Two prefixes of a document with the same namespace.

- Severity: Warning
- Group: Prefixes
- ID: `prefix.duplicate-namespace`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"prefix.duplicate-namespace" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
