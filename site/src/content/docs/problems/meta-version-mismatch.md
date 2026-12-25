---
title: "Version mismatch"
description: "owl:versionInfo does not match the version in the version IRI."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

owl:versionInfo does not match the version in the version IRI.

- Severity: Warning
- Group: Metadata
- ID: `meta.version-mismatch`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"meta.version-mismatch" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
