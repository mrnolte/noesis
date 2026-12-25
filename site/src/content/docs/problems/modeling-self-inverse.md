---
title: "Inverse to itself"
description: "A property defined as inverse of itself: it is symmetric."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A property defined as inverse of itself: it is symmetric.

- Severity: Weak warning
- Group: Modeling (OOPS!)
- ID: `modeling.self-inverse`

## Why It Matters

A property inverse to itself is symmetric; saying so directly is clearer and avoids misreading it as an oversight.

This is pitfall P25 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.self-inverse" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
