---
title: "Unreadable file"
description: "A project file that cannot be read."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A project file that cannot be read.

- Severity: Error
- Group: Project
- ID: `project.unreadable`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.unreadable" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
