---
title: "No ontology IRI"
description: "A project file without owl:Ontology or without ontology IRI."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A project file without owl:Ontology or without ontology IRI.

- Severity: Warning
- Group: Project
- ID: `project.missing-ontology-iri`

## Why It Matters

Without an ontology declaration and IRI, other ontologies cannot import it and tools cannot tell which ontology the file holds.

This is pitfall P38, P39 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.missing-ontology-iri" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
