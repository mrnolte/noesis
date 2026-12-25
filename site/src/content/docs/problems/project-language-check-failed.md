---
title: "Language check failed"
description: "A check of OWL 2 DL or of a profile target could not be computed because of an internal error; its findings may be missing until the next change."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A check of OWL 2 DL or of a profile target could not be computed because of an internal error; its findings may be missing until the next change.

- Severity: Error
- Group: Language
- ID: `project.language-check-failed`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.language-check-failed" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
