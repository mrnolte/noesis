---
title: "Wrong equivalent properties"
description: "Equivalent properties with different domains or ranges."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Equivalent properties with different domains or ranges.

- Severity: Warning
- Group: Modeling (OOPS!)
- ID: `modeling.wrong-equivalent-properties`

## Why It Matters

Equivalent properties share their domains and ranges; when these differ, the reasoner puts individuals into the classes of both.

This is pitfall P27 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.wrong-equivalent-properties" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
