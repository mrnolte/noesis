---
title: "Duplicate annotation"
description: "The same annotation in several ontologies of the closure."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

The same annotation in several ontologies of the closure.

- Severity: Weak warning
- Group: Project
- ID: `project.duplicate-annotation`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.duplicate-annotation" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
