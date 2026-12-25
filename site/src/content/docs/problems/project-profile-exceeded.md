---
title: "Beyond the target"
description: "An axiom that uses more than the target of its ontology or imports closure allows (a profile or a description logic name)."
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

An axiom that uses more than the target of its ontology or imports closure allows (a profile or a description logic name).

- Severity: Warning
- Group: Language
- ID: `project.profile-exceeded`

## Why It Matters

The target says which reasoners and tools the ontology is meant for; an axiom beyond it may make them slow, incomplete or refuse the ontology.

## Turn It Off or Change Its Severity

In Noesis, open **File › Settings…** and go to **Tools › Inspections**. In a [settings file](../../reference/settings/#files):

```toml
[diagnostics.rules]
"project.profile-exceeded" = false
```

For another severity, write `"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"` instead of `false`.
