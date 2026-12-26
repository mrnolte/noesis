---
title: "Same label"
description: "Several classes with the same label in one language, not declared equivalent."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Several classes with the same label in one language, not declared equivalent.

- Severity: Info
- Group: Modeling (OOPS!)
- ID: `modeling.same-label`

## Why It Matters

Classes with the same label cannot be told apart by people: in lists, search results and documentation they look the same.

This is pitfall P32 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.same-label" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
