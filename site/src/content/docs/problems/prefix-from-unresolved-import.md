---
title: "Prefix of an unresolved import"
description: "A prefix for the namespace of an import that does not resolve."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A prefix for the namespace of an import that does not resolve.

- Severity: Weak warning
- Group: Prefixes
- ID: `prefix.from-unresolved-import`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"prefix.from-unresolved-import" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
