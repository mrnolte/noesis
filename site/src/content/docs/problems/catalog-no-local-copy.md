---
title: "No local copy"
description: "An import resolved only from the web."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An import resolved only from the web.

- Severity: Weak warning
- Group: Catalogs
- ID: `catalog.no-local-copy`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"catalog.no-local-copy" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
