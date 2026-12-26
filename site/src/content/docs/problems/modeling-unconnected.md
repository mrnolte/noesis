---
title: "Unconnected element"
description: "A class or property that no axiom relates to anything."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A class or property that no axiom relates to anything.

- Severity: Info
- Group: Modeling (OOPS!)
- ID: `modeling.unconnected`

## Why It Matters

An element nothing relates to adds nothing a reasoner can use and is easily overlooked; often it was left over or forgotten.

This is pitfall P04 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.unconnected" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
