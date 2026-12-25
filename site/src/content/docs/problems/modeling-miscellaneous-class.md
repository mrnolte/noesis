---
title: "Miscellaneous class"
description: "A class for everything its siblings do not cover (“Other…”, “Misc…”)."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A class for everything its siblings do not cover (“Other…”, “Misc…”).

- Severity: Info
- Group: Modeling (OOPS!)
- ID: `modeling.miscellaneous-class`

## Why It Matters

A catch-all class has no meaning of its own: it collects what does not fit elsewhere and changes meaning whenever its siblings change.

This is pitfall P21 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.miscellaneous-class" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
