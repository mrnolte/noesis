---
title: "Ontology not on the web"
description: "The ontology IRI returns neither the ontology nor its documentation."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

The ontology IRI returns neither the ontology nor its documentation.

- Severity: Warning
- Group: Modeling (OOPS!)
- ID: `modeling.not-on-web`

## Why It Matters

Others cannot look the ontology up at its IRI: tools resolving imports and readers following links find nothing.

This is pitfall P37 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.not-on-web" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
