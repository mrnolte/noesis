---
title: "Duplicate statement"
description: "A Turtle statement or RDF/XML node element with the same text and bindings as an earlier one. Both read as the same triples, except that a blank node without a label is a fresh one in each: the second may make another anonymous individual."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

A Turtle statement or RDF/XML node element with the same text and bindings as an earlier one. Both read as the same triples, except that a blank node without a label is a fresh one in each: the second may make another anonymous individual.

- Severity: Warning
- Group: Syntax
- ID: `syntax.duplicate-statement`

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"syntax.duplicate-statement" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
