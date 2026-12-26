---
title: "Wrong transitive property"
description: "A transitive property whose domain and range differ."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A transitive property whose domain and range differ.

- Severity: Warning
- Group: Modeling (OOPS!)
- ID: `modeling.wrong-transitive`

## Why It Matters

A transitive property links a subject to objects further along the chain; with differing domain and range the reasoner infers wrong class memberships.

This is pitfall P29 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.wrong-transitive" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
