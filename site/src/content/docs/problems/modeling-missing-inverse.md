---
title: "Missing inverse"
description: "An object property without inverse that is not symmetric."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An object property without inverse that is not symmetric.

- Severity: Info
- Group: Modeling (OOPS!)
- ID: `modeling.missing-inverse`

## Why It Matters

Without an inverse the relation is named in one direction only; queries and readers going the other way have to spell it out themselves.

This is pitfall P13 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.missing-inverse" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
