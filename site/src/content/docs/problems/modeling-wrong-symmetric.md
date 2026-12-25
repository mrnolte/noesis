---
title: "Wrong symmetric property"
description: "A symmetric property whose domain and range differ."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A symmetric property whose domain and range differ.

- Severity: Warning
- Group: Modeling (OOPS!)
- ID: `modeling.wrong-symmetric`

## Why It Matters

Each statement of a symmetric property also holds the other way round, so subject and object must fit both domain and range; otherwise the reasoner puts them into both classes.

This is pitfall P28 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.wrong-symmetric" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
