---
title: "Wrong inverse"
description: "Inverse properties whose domain and range do not match."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Inverse properties whose domain and range do not match.

- Severity: Warning
- Group: Modeling (OOPS!)
- ID: `modeling.wrong-inverse`

## Why It Matters

Inverse properties swap domain and range; when they do not match, the reasoner puts individuals into the wrong classes.

This is pitfall P05 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.wrong-inverse" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
