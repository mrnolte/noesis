---
title: "Missing disjointness"
description: "An ontology with classes, but no disjointness axiom."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An ontology with classes, but no disjointness axiom.

- Severity: Weak warning
- Group: Modeling (OOPS!)
- ID: `modeling.missing-disjointness`

## Why It Matters

Without disjointness the reasoner cannot notice an individual or class placed in categories that exclude each other, so many modeling errors stay hidden.

This is pitfall P10 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.missing-disjointness" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
