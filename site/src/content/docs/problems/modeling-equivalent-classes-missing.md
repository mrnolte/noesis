---
title: "Equivalent classes not declared"
description: "Classes with the same label in different namespaces, not declared equivalent."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Classes with the same label in different namespaces, not declared equivalent.

- Severity: Weak warning
- Group: Modeling (OOPS!)
- ID: `modeling.equivalent-classes-missing`

## Why It Matters

Classes meant alike in different namespaces but not declared equivalent split the data: a query over one misses the individuals of the other.

This is pitfall P30 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.equivalent-classes-missing" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
