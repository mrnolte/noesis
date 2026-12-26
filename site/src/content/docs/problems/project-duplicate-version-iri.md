---
title: "Duplicate version IRI"
description: "Several project files with the same version IRI."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Several project files with the same version IRI.

- Severity: Warning
- Group: Project
- ID: `project.duplicate-version-iri`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.duplicate-version-iri" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
