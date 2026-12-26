---
title: "Duplicate ontology IRI"
description: "Several project files with the same ontology IRI."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Several project files with the same ontology IRI.

- Severity: Error
- Group: Project
- ID: `project.duplicate-ontology-iri`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.duplicate-ontology-iri" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
