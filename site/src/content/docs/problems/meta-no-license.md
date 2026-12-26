---
title: "No license"
description: "The ontology declares no license."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

The ontology declares no license.

- Severity: Weak warning
- Group: Metadata
- ID: `meta.no-license`

## Why It Matters

Without a license, others cannot tell whether and how they may reuse the ontology, so it is reused less or against the authors' intent.

This is pitfall P41 of the [OOPS! catalog](https://oops.linkeddata.es/catalogue.jsp).

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"meta.no-license" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
