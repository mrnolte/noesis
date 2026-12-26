---
title: "Label missing in a language"
description: "An entity with labels, but none in one of the project's content languages."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An entity with labels, but none in one of the project's content languages.

- Severity: Info
- Group: Literals
- ID: `label.missing-language`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"label.missing-language" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
