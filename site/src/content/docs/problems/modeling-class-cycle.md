---
title: "Cycle in the class hierarchy"
description: "Classes that are subclasses of each other."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Classes that are subclasses of each other.

- Severity: Warning
- Group: Modeling (OOPS!)
- ID: `modeling.class-cycle`

## Why It Matters

Classes that are subclasses of each other are equivalent, which is rarely meant; the hierarchy no longer says which is more general.

This is pitfall P06 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.class-cycle" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
