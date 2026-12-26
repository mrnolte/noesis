---
title: "Recursive definition"
description: "A class used in its own definition."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A class used in its own definition.

- Severity: Weak warning
- Group: Modeling (OOPS!)
- ID: `modeling.recursive-definition`

## Why It Matters

A class defined through itself gives the reasoner nothing to go on: the definition says less than it seems to.

This is pitfall P24 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.recursive-definition" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
