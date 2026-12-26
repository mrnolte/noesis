---
title: "Unusable target"
description: "The project settings set a target for a file the project does not have (renamed or deleted outside Noesis), or one that is no profile or description logic name."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

The project settings set a target for a file the project does not have (renamed or deleted outside Noesis), or one that is no profile or description logic name.

- Severity: Weak warning
- Group: Language
- ID: `project.target-unusable`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.target-unusable" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
