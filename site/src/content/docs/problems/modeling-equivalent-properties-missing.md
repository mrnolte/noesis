---
title: "Equivalent properties not declared"
description: "Properties with the same name or label in different namespaces, not declared equivalent."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Properties with the same name or label in different namespaces, not declared equivalent.

- Severity: Weak warning
- Group: Modeling (OOPS!)
- ID: `modeling.equivalent-properties-missing`

## Why It Matters

Two properties meant alike but not declared equivalent split the data: a query over one misses what was said with the other.

This is pitfall P12 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.equivalent-properties-missing" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
