---
title: "Missing comment"
description: "A class or property without comment or definition."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A class or property without comment or definition.

- Severity: Info
- Group: Metadata
- ID: `annotation.missing-comment`

## Why It Matters

Without a definition, readers must guess the meaning from the name, and different people end up using the term differently.

This is pitfall P08 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"annotation.missing-comment" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
