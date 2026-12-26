---
title: "Conflicting catalogs"
description: "Two catalogs map the same IRI to different files."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Two catalogs map the same IRI to different files.

- Severity: Error
- Group: Project
- ID: `project.catalog-conflict`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.catalog-conflict" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
