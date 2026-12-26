---
title: "Synonyms as classes"
description: "Named classes of one namespace declared equivalent: probably synonyms of one concept."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Named classes of one namespace declared equivalent: probably synonyms of one concept.

- Severity: Info
- Group: Modeling (OOPS!)
- ID: `modeling.synonym-classes`

## Why It Matters

Equivalent classes in one namespace usually repeat one concept under two names; the duplicate confuses users and invites diverging annotations. A synonym is better a second label of one class.

This is pitfall P02 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"modeling.synonym-classes" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
