---
title: "Undeclared entity"
description: "An entity used, but declared nowhere in the import closure."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An entity used, but declared nowhere in the import closure.

- Severity: Warning
- Group: Entities
- ID: `owl.undeclared-entity`

## Why It Matters

Without a declaration, tools cannot tell whether the IRI names a class, a property or an individual, readers and reasoners may take it differently, and a mistyped IRI goes unnoticed.

This is pitfall P34, P35 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"owl.undeclared-entity" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
