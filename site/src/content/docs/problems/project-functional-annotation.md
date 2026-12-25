---
title: "Several values of a functional annotation"
description: "An entity with several labels in one language."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An entity with several labels in one language.

- Severity: Warning
- Group: Project
- ID: `project.functional-annotation`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.functional-annotation" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
