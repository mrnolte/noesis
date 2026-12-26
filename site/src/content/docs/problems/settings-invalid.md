---
title: "Invalid setting"
description: "A settings file that does not read, or a value that does not fit its option; the value does not count, and the one of the layer before or the default does."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A settings file that does not read, or a value that does not fit its option; the value does not count, and the one of the layer before or the default does.

- Severity: Warning
- Group: Project
- ID: `settings.invalid`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"settings.invalid" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
