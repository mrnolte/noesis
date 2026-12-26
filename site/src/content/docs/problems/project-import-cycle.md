---
title: "Import cycle"
description: "Ontologies that import each other, or one that imports itself."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Ontologies that import each other, or one that imports itself.

- Severity: Warning
- Group: Project
- ID: `project.import-cycle`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.import-cycle" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
