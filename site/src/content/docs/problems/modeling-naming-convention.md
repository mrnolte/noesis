---
title: "Mixed naming conventions"
description: "Entities of one ontology named after different conventions."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Entities of one ontology named after different conventions.

- Severity: Info
- Group: Modeling (OOPS!)
- ID: `modeling.naming-convention`

## Why It Matters

Mixed conventions make names hard to guess and to read, and lead to near-duplicate entities.

This is pitfall P22 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.naming-convention" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
