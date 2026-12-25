---
title: "Syntax error"
description: "A block of a source text that does not parse, or a file that does not load."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A block of a source text that does not parse, or a file that does not load.

- Severity: Error
- Group: Syntax
- ID: `syntax.parse-error`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"syntax.parse-error" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
