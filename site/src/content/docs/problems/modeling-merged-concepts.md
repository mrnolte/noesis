---
title: "Merged concepts"
description: "A class whose name joins concepts with “And” or “Or”."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A class whose name joins concepts with “And” or “Or”.

- Severity: Info
- Group: Modeling (OOPS!)
- ID: `modeling.merged-concepts`

## Why It Matters

A class for “A and B” or “A or B” mixes two concepts; two classes, combined by intersection or union where needed, can each be reused.

This is pitfall P07 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.merged-concepts" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
