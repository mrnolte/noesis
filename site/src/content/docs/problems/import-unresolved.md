---
title: "Unresolved import"
description: "An import that neither a catalog, a project file nor the web resolves."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An import that neither a catalog, a project file nor the web resolves.

- Severity: Error
- Group: Imports
- ID: `import.unresolved`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"import.unresolved" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
