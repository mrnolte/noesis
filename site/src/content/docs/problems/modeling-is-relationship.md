---
title: "Relationship “is”"
description: "An object property named “is” instead of subclass, type or sameAs."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An object property named “is” instead of subclass, type or sameAs.

- Severity: Warning
- Group: Modeling (OOPS!)
- ID: `modeling.is-relationship`

## Why It Matters

A reasoner treats “is” as an ordinary relation and draws nothing from it; subclass, type or sameAs carry the meaning that was intended.

This is pitfall P03 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.is-relationship" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
