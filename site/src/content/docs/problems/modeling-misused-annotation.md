---
title: "Misused annotation"
description: "A label longer than the comment, equal to it, or empty, or an only label that reads like a description."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A label longer than the comment, equal to it, or empty, or an only label that reads like a description.

- Severity: Info
- Group: Modeling (OOPS!)
- ID: `modeling.misused-annotation`

## Why It Matters

Label and comment have different jobs, a short name and an explanation; swapped, equal or empty texts leave readers without an explanation, and a description as the only label leaves them without a name.

This is pitfall P20 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.misused-annotation" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
