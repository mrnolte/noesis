---
title: "Namespace hijacking"
description: "A term in the namespace of another ontology that this ontology does not define."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A term in the namespace of another ontology that this ontology does not define.

- Severity: Warning
- Group: Modeling (OOPS!)
- ID: `modeling.namespace-hijacking`

## Why It Matters

A term in another ontology's namespace looks like part of that ontology, though it does not define it; others may rely on a meaning it never had.

This is pitfall P40 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.namespace-hijacking" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
