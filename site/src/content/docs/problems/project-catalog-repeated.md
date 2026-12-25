---
title: "Repeated catalog entry"
description: "Two entries of one catalog map the same IRI to the same file; the later one has no effect."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Two entries of one catalog map the same IRI to the same file; the later one has no effect.

- Severity: Warning
- Group: Project
- ID: `project.catalog-repeated`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.catalog-repeated" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
