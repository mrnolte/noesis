---
title: "Text without language"
description: "A literal of a text property (label, comment, definition) without language tag."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A literal of a text property (label, comment, definition) without language tag.

- Severity: Weak warning
- Group: Literals
- ID: `literal.no-language`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"literal.no-language" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
