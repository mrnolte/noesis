# ACME Safety Rules (excerpt)

## SR-14 Handling of hazardous materials

Every process in which a hazardous material participates requires a safety permit issued by the safety officer
before it may start. The rule applies to all shifts and to subcontracted processes.

In the ontology: `Process and (hasParticipant some HazardousMaterial) SubClassOf requiresPermit some SafetyPermit`.

## SR-15 Machine registration

All machines must be registered in the maintenance system before commissioning (`safetyNote` on `Machine`).
