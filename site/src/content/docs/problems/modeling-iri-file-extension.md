---
title: "File extension in the ontology IRI"
description: "An ontology IRI that ends with a file extension like .owl."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An ontology IRI that ends with a file extension like .owl.

- Severity: Info
- Group: Modeling (OOPS!)
- ID: `modeling.iri-file-extension`

## Why It Matters

The IRI names the ontology, not a file in one format; with an extension it breaks when format or place changes, and the server cannot offer other formats.

This is pitfall P36 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.iri-file-extension" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
