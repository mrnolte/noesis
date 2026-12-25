---
title: "Inverse of a symmetric property"
description: "A symmetric property with an inverse."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A symmetric property with an inverse.

- Severity: Weak warning
- Group: Modeling (OOPS!)
- ID: `modeling.inverse-of-symmetric`

## Why It Matters

A symmetric property is its own inverse, so a declared inverse becomes equivalent to it, which is rarely meant.

This is pitfall P26 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.inverse-of-symmetric" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
