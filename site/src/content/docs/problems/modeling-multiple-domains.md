---
title: "Several domains or ranges"
description: "A property with more than one domain or range axiom: they mean the intersection."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A property with more than one domain or range axiom: they mean the intersection.

- Severity: Warning
- Group: Modeling (OOPS!)
- ID: `modeling.multiple-domains`

## Why It Matters

Several domain or range axioms mean their intersection, not their union: subject or object must belong to all the classes, which usually was not intended.

This is pitfall P19 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.multiple-domains" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
