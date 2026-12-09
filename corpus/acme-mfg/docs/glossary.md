# ACME Manufacturing Glossary

Terms of the ACME Manufacturing Ontology (`mfg`). Definitions in the ontology are authoritative; this page
explains how the plant uses them.

## asset

Material entity owned and maintained by the plant. Every machine, component and sensor is an asset.

## machine

A physical asset that applies mechanical, electrical or thermal power to perform a manufacturing operation on a
workpiece. Excludes hand tools and purely passive fixtures such as jigs and racks.

## component

Separately replaceable part of an assembly. Use *has component* for such parts and *has continuant part* (BFO)
for parts that cannot be replaced individually.

## maintenance candidate

Defined class computed by the reasoner. Never assert it on an individual.
