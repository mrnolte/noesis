---
title: "Catalog target with other IRI"
description: "A catalog maps an IRI to a file that declares another ontology IRI."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A catalog maps an IRI to a file that declares another ontology IRI.

- Severity: Error
- Group: Project
- ID: `project.catalog-iri-mismatch`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.catalog-iri-mismatch" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
