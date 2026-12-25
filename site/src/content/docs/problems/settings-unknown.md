---
title: "Unknown setting"
description: "A key in a settings file that no option has, often a typo, or a settings file written by a newer Noesis."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A key in a settings file that no option has, often a typo, or a settings file written by a newer Noesis.

- Severity: Weak warning
- Group: Project
- ID: `settings.unknown`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"settings.unknown" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
