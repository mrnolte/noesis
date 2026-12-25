---
title: "Missing label"
description: "A class or property without label."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A class or property without label.

- Severity: Info
- Group: Metadata
- ID: `annotation.missing-label`

## Why It Matters

Without a label, people see only the IRI: the ontology is hard to read, to search and to reuse.

This is pitfall P08 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"annotation.missing-label" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
