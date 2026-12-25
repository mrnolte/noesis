---
title: "Unused import"
description: "An import none of whose entities the ontology uses."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An import none of whose entities the ontology uses.

- Severity: Warning
- Group: Imports
- ID: `import.unused`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"import.unused" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
