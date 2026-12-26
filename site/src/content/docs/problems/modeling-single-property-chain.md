---
title: "Chain of one property"
description: "A property chain with just one property."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A property chain with just one property.

- Severity: Info
- Group: Modeling (OOPS!)
- ID: `modeling.single-property-chain`

## Why It Matters

A chain of one property only says that it is a subproperty of the other; a SubPropertyOf axiom says that plainly.

This is pitfall P33 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.single-property-chain" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
