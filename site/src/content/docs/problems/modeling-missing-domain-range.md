---
title: "Missing domain or range"
description: "An object or data property without domain or range."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An object or data property without domain or range.

- Severity: Weak warning
- Group: Modeling (OOPS!)
- ID: `modeling.missing-domain-range`

## Why It Matters

Without domain and range the property says nothing about what it connects: a reasoner infers nothing from its use, and users may apply it to anything.

This is pitfall P11 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.missing-domain-range" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
