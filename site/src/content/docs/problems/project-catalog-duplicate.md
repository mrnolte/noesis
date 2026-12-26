---
title: "Duplicate catalog entry"
description: "Two entries of one catalog map the same IRI to different files."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Two entries of one catalog map the same IRI to different files.

- Severity: Error
- Group: Project
- ID: `project.catalog-duplicate`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.catalog-duplicate" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
