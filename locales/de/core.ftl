# Was der Kern sagt: Probleme, Quickfixes, Prüfungen, Fehler, Aufgaben und Rückgängig-Schritte. Fachbegriffe: Klasse,
# Objekteigenschaft, Dateneigenschaft, Annotationseigenschaft, Individuum, Datentyp, Axiom, Entität; Schlüsselwörter der
# Manchester-Syntax und Namen aus OWL bleiben englisch.

## Aufzählungen: „a, b und c“

list-comma = {", "}
list-and = {" "}und{" "}

## Aufzählungen: „a, b, c“

list-more = { $first }, { $rest }

## Arten von Entitäten

kind-lower = { $kind ->
    [Class] Klasse
    [ObjectProperty] Objekteigenschaft
    [DataProperty] Dateneigenschaft
    [AnnotationProperty] Annotationseigenschaft
    [NamedIndividual] Individuum
   *[Datatype] Datentyp
    }
kind-title = { $kind ->
    [Class] Klasse
    [ObjectProperty] Objekteigenschaft
    [DataProperty] Dateneigenschaft
    [AnnotationProperty] Annotationseigenschaft
    [NamedIndividual] Individuum
   *[Datatype] Datentyp
    }
kind-a = { $kind ->
    [Class] eine Klasse
    [ObjectProperty] eine Objekteigenschaft
    [DataProperty] eine Dateneigenschaft
    [AnnotationProperty] eine Annotationseigenschaft
    [NamedIndividual] ein Individuum
   *[Datatype] ein Datentyp
    }
kind-plural-title = { $kind ->
    [Class] Klassen
    [ObjectProperty] Objekteigenschaften
    [DataProperty] Dateneigenschaften
    [AnnotationProperty] Annotationseigenschaften
    [NamedIndividual] Individuen
   *[Datatype] Datentypen
    }
kind-the = { $kind ->
    [Class] Die Klasse
    [ObjectProperty] Die Objekteigenschaft
    [DataProperty] Die Dateneigenschaft
    [AnnotationProperty] Die Annotationseigenschaft
    [NamedIndividual] Das Individuum
   *[Datatype] Der Datentyp
    }

## Probleme: was falsch ist

problem-version-mismatch = { $property } „{ $info }“ passt nicht zur Versions-IRI ({ $version })
problem-no-license = Die Ontologie gibt keine Lizenz an
problem-no-language = Text ohne Sprachangabe in { $property }
problem-label-missing-language = { $entity } hat kein Label in { $languages }
problem-import-cycle = Der Import von { $import } schließt einen Importzyklus
problem-import-unused = Keine Entität aus { $import } wird verwendet
problem-prefix-unused = Das Präfix { $prefix } wird nie verwendet
problem-duplicate-namespace = Das Präfix { $prefix } hat denselben Namensraum wie { $other }
problem-prefix-of-unresolved-import = Das Präfix { $prefix } gehört zum nicht aufgelösten Import { $import }
problem-undeclared = { $entity } ist nicht deklariert
problem-deprecated = { $entity } ist veraltet
problem-deprecated-replaced = { $entity } ist veraltet; ersetzt durch { $replacement }
problem-punning = { $entity } ist deklariert als { $kinds }
problem-missing-label = { kind-the } { $entity } hat kein Label
problem-missing-comment = { kind-the } { $entity } hat weder Kommentar noch Definition
problem-is-relationship = { kind-the } { $entity } steht für „ist“: SubClassOf, eine Klassenzugehörigkeit oder SameIndividual verwenden
problem-unconnected = { kind-the } { $entity } ist mit nichts verbunden
problem-merged-concepts = { kind-the } { $entity } scheint mehrere Begriffe zu vermischen
problem-miscellaneous-class = { kind-the } { $entity } scheint eine Sammelklasse zu sein
problem-missing-domain = { kind-the } { $entity } hat keine Domain
problem-missing-range = { kind-the } { $entity } hat keine Range
problem-missing-domain-and-range = { kind-the } { $entity } hat weder Domain noch Range
problem-missing-inverse = { kind-the } { $entity } hat keine Inverse
problem-recursive-definition = { kind-the } { $entity } kommt in der eigenen Definition vor
problem-self-inverse = { kind-the } { $entity } ist zu sich selbst invers
problem-wrong-symmetric = { kind-the } { $entity } ist symmetrisch, aber Domain und Range sind verschieden
problem-wrong-transitive = { kind-the } { $entity } ist transitiv, aber Domain und Range sind verschieden
problem-single-property-chain = { kind-the } { $entity } hat eine Eigenschaftskette aus nur einer Eigenschaft
problem-duplicate-ontology-iri = { $file } hat dieselbe Ontologie-IRI wie eine andere Projektdatei: { $iris }
problem-duplicate-version-iri = { $file } hat dieselbe Versions-IRI wie eine andere Projektdatei: { $iris }
problem-synonym-classes = { $entities } sind äquivalent: Synonyme eines Begriffs?
problem-wrong-inverse = { $entities } sind invers, aber Domains und Ranges passen nicht zusammen
problem-inverse-of-symmetric = { $entities } sind invers, aber die erste ist symmetrisch
problem-wrong-equivalent-properties = { $entities } sind äquivalent, aber Domains oder Ranges sind verschieden
problem-same-label = { $entities } haben dasselbe Label
problem-equivalent-missing = { $entities } haben denselben Namen oder dasselbe Label, sind aber nicht als äquivalent deklariert
problem-namespace-hijacking = { $entities } liegt im Namensraum von { $ontology }, wo es nicht definiert ist
problem-namespace-hijacking-unnamed = { $entities } liegt im Namensraum einer anderen Ontologie, die es nicht definiert
problem-several-domains = { $property } hat mehrere Domains
problem-several-ranges = { $property } hat mehrere Ranges
problem-several-domains-and-ranges = { $property } hat mehrere Domains und Ranges
problem-class-cycle = Zyklus in der Klassenhierarchie: { $classes }
problem-misused-annotation = Label und Kommentar von { $entity } wirken vertauscht oder leer
problem-describing-label = Das einzige Label „{ $label }“ liest sich wie eine Beschreibung
problem-naming-convention = { $entities } { $count ->
    [one] ist
   *[other] sind
    } nicht wie die anderen in { $majority } benannt
problem-values-without-language = { $entity } hat { $count } Werte ohne Sprachangabe von { $property }
problem-values-in-language = { $entity } hat { $count } Werte @{ $language } von { $property }
problem-duplicate-annotation = Dieselbe Annotation von { $entity } steht in { $count } Ontologien
problem-missing-ontology-iri = { $file } hat keine Ontologie-IRI
problem-missing-disjointness = Die Ontologie hat keine Disjunktheitsaxiome
problem-iri-file-extension = Die Ontologie-IRI endet mit einer Dateiendung
problem-not-on-web = { $iri } liefert weder RDF noch HTML
problem-import-unresolved = Der Import { $import } lässt sich nicht auflösen
problem-no-local-copy = Der Import { $import } von { $importers } kommt nur aus dem Web
problem-catalog-repeated = { $iri } ist noch einmal derselben Datei zugeordnet wie in Zeile { $line }
problem-catalog-mapped-twice = { $iri } ist verschiedenen Zielen zugeordnet
problem-catalog-iri-mismatch = Der Katalog ordnet { $iri } der Datei { $file } zu, die { $declared } deklariert
problem-catalog-iri-case = Der Katalog ordnet { $iri } der Datei { $file } zu, die { $declared } deklariert. Die IRIs unterscheiden sich nur in der Groß- und Kleinschreibung.
problem-catalog-unreadable = Der Katalog ist kein wohlgeformter XML-Katalog: { $why }
problem-catalog-target-missing = Der Katalog ordnet { $iri } der Datei { $file } zu, die es nicht gibt
problem-next-catalog-missing = Den nächsten Katalog { $file } gibt es nicht
problem-catalog-rewrite-target-missing = IRIs, die mit { $start } beginnen, werden auf den Ordner { $folder } umgeschrieben, den es nicht gibt
problem-catalog-shadowed = { $iri } ist schon vorher derselben Datei zugeordnet, in { $file } Zeile { $line }; dieser Eintrag wird nie verwendet
problem-unreadable = Die Datei lässt sich nicht lesen: { $why }
problem-load-failed = Die Datei lässt sich nicht laden: { $why }
problem-duplicate-statement = Diese Aussage ist dieselbe wie die in Zeile { $line }
problem-target-unusable = Das Sprachziel von { $file } gilt nicht
problem-language-check-failed = Die Sprachprüfung von { $name } für OWL 2 { $profile } ist fehlgeschlagen
problem-language-check-failed-closure = Die Sprachprüfung von { $name } für OWL 2 { $profile } ist fehlgeschlagen (Importhülle)
problem-outside-dl = { $what }, außerhalb von OWL 2 DL
problem-beyond-target = { $what }, über das Ziel { $target } von { $name } hinaus
problem-beyond-target-closure = { $what }, über das Ziel { $target } der Importhülle von { $name } hinaus
problem-axioms-beyond-target = { $count ->
    [one] 1 Axiom geht
   *[other] { $count } Axiome gehen
    } über das Ziel { $target } von { $name } hinaus
problem-axioms-beyond-target-closure = { $count ->
    [one] 1 Axiom geht
   *[other] { $count } Axiome gehen
    } über das Ziel { $target } der Importhülle von { $name } hinaus
problem-command-read-only = Der Befehl ändert schreibgeschützte Dokumente
problem-command-conflict = „{ $command }“ wurde nicht ausgeführt: { $why }
problem-change-conflict = Die Änderung wurde nicht ausgeführt: { $why }
problem-command-invalid = Der Befehl wurde abgelehnt
problem-syntax-expected = Syntaxfehler: { $expected } erwartet
problem-syntax = Syntaxfehler: Der Text lässt sich hier nicht lesen
problem-not-owl = Die Aussage lässt sich nicht als OWL lesen; Horned-OWL lehnt sie ab

## Probleme: Näheres

detail-pitfall = { $why } OOPS! { $pitfall }.
detail-no-language = Labels, Kommentare und Definitionen sind Text in einer Sprache.
detail-import-cycle = Der Zyklus wird einmal geladen.
detail-import-unused = Weder die Ontologie noch ihre Importe deklarieren eine Entität, auf die sich dieses Dokument bezieht.
detail-prefix-unused = Keine IRI des Dokuments beginnt mit { $namespace }.
detail-namespace = { $namespace }
detail-undeclared = Verwendet als { kind-lower }, aber nirgends in der Importhülle deklariert.
detail-undeclared-similar = Verwendet als { kind-lower }, aber nirgends in der Importhülle deklariert. Ähnlich: { $similar }.
detail-duplicate-iri = Importe davon löst der Katalog auf, sonst gilt die Datei mit dem kürzesten Pfad.
detail-functional-annotation = Je Sprache gibt es nur ein Label: eines behalten.
detail-not-on-web = Die Ontologie-IRI soll zu einer Webseite oder einer RDF-Darstellung führen. OOPS! P37. Fehlende Kopien im Offline-Betrieb und Übertragungsfehler werden nicht gemeldet.
detail-catalog-repeated = Innerhalb eines Katalogs gilt der erste Eintrag; dieser hier bewirkt nichts und kann weg.
detail-catalog-mapped-twice = Der nächstgelegene Katalog gilt; innerhalb eines Katalogs gilt der erste Eintrag.
detail-catalog-iri-mismatch = Das Ziel wird trotz der Abweichung geladen.
detail-unreadable = Die zuletzt geladene Fassung bleibt geladen.
foreign = { $text }
detail-web-fetched = Aus dem Web aufgelöst, gerade abgerufen.
detail-web-cached = Aus dem Web aufgelöst, zwischengespeichert { $age }.
detail-web-confirmed = Aus dem Web aufgelöst, zwischengespeichert { $age }, vom Server bestätigt.
detail-web-stale = Aus dem Web aufgelöst, zwischengespeichert { $age }, womöglich nicht mehr aktuell.
age-moments = vor weniger als einer Minute
age-minutes = vor { $count } min
age-hours = vor { $count } h
age-days = { $count ->
    [one] vor 1 Tag
   *[other] vor { $count } Tagen
    }
detail-duplicate-statement = Beide werden als dieselben Tripel gelesen, nur ist ein leerer Knoten ohne Label jedes Mal ein neuer: Die zweite Aussage erzeugt womöglich ein weiteres anonymes Individuum.
detail-block-left-out = Nur der Block ab Zeile { $line } fehlt; der Rest des Dokuments ist geladen.
detail-target-unusable = { $why }. Das Ziel in den Kennzahlen der Ontologie oder auf der Seite „Projekt“ der Einstellungen neu setzen oder entfernen.
target-no-file = Das Projekt hat diese Datei nicht
target-no-name = „{ $text }“ ist weder ein Profil noch der Name einer Beschreibungslogik: { $why }
target-several-names = Mehr als ein Name einer Beschreibungslogik
detail-language-check-failed = Ein interner Fehler. Befunde zu diesem Ziel fehlen womöglich; die Prüfung läuft nach der nächsten Änderung erneut.
detail-outside-dl = DL-Reasoner nehmen nur OWL 2 DL an; außerhalb davon lesen die meisten Werkzeuge die Ontologie als OWL 2 Full.
detail-beyond-target = Das Ziel sagt, für welche Reasoner und Werkzeuge die Ontologie gedacht ist. Es lässt sich in den Kennzahlen der Ontologie oder im Fenster „Sprache“ ändern.
detail-setting-invalid = Der Wert zählt nicht: Es gilt der der Ebene davor oder der Standardwert.
detail-setting-unknown = Noesis lässt ihn stehen und verwendet ihn nicht.

## Warum sich ein Import nicht auflösen lässt

attempts = { $attempts }.
attempts-more = { $first }; { $rest }
attempt-catalog = { $place ->
    [first] Der
   *[later] der
    } Katalog { $catalog } ordnet ihn in Zeile { $line } der Datei { $file } zu, die es nicht gibt
attempt-not-http = { $place ->
    [first] Er
   *[later] er
    } ist weder eine Datei noch eine Web-IRI
attempt-offline = { $place ->
    [first] Offline
   *[later] offline
    }, und der Cache hat keine Kopie
attempt-http = { $place ->
    [first] Das
   *[later] das
    } Web antwortet mit HTTP { $status }
attempt-network = { $place ->
    [first] Die
   *[later] die
    } Anfrage scheitert: { $why }

## Stellen eines Problems im Modell, für die Suche

place-prefix = Präfix { $prefix }
place-ontology = Ontologie

## Quickfixes

fix-set-version-info = owl:versionInfo auf „{ $version }“ setzen
fix-set-version-iri = Versions-IRI auf { $iri } setzen
fix-add-license = Lizenz hinzufügen …
fix-tag-as = Als @{ $language } kennzeichnen
fix-add-label-in = Label @{ $language } hinzufügen …
fix-add-label = Label „{ $label }“@{ $language } hinzufügen
fix-add-comment = Kommentar hinzufügen …
fix-remove-import = Import entfernen
fix-remove-prefix = Präfix { $prefix } entfernen
fix-remove-unused-prefixes = Alle { $count } unbenutzten Präfixe entfernen
fix-merge-prefix = Mit { $prefix } zusammenführen
fix-declare-as = Als { kind-title } in { $file } deklarieren
fix-declare-as-instead = Stattdessen als { kind-title } deklarieren
fix-replace-with = Durch { $entity } ersetzen
fix-replace-with-here = Hier durch { $entity } ersetzen
fix-replace-with-everywhere = In allen { $count } Axiomen durch { $entity } ersetzen
fix-remove-axiom = Axiom entfernen
fix-remove-declaration = Deklaration als { kind-title } entfernen
fix-delete-entity = { $entity } löschen
fix-replace-with-subclass = Durch SubClassOf ersetzen
fix-replace-with-subproperty = Durch SubPropertyOf ersetzen
fix-add-domain = Domain hinzufügen …
fix-add-range = Range hinzufügen …
fix-create-inverse = Inverse { $entity } anlegen
fix-remove-symmetric = Symmetrie entfernen
fix-remove-transitive = Transitivität entfernen
fix-make-symmetric = Symmetrisch machen
fix-remove-inverse = InverseOf entfernen
fix-remove-equivalence = Äquivalenz entfernen
fix-declare-equivalent = { $first } und { $second } als äquivalent deklarieren
fix-combine-domains-union = Domains zur Vereinigung zusammenfassen
fix-combine-domains-intersection = Domains zum Durchschnitt zusammenfassen
fix-combine-ranges-union = Ranges zur Vereinigung zusammenfassen
fix-combine-ranges-intersection = Ranges zum Durchschnitt zusammenfassen
fix-remove-subclass = { $class } SubClassOf { $parent } entfernen
fix-make-classes-equivalent = Klassen äquivalent machen
fix-swap-label-and-comment = Label und Kommentar tauschen
fix-remove-duplicate-in = Dublette in { $file } entfernen
fix-keep-value = { $language ->
    [en] Alle englischen Labels außer { $value } löschen
    [de] Alle deutschen Labels außer { $value } löschen
    [untagged] Alle Labels ohne Sprachangabe außer { $value } löschen
   *[other] Alle Labels mit Sprachcode „{ $language }“ außer { $value } löschen
    }
fix-make-comment = { $value } zum Kommentar machen
fix-make-comment-and-label = { $language ->
    [untagged] { $value } zum Kommentar machen und „{ $label }“ als Label setzen
   *[other] { $value } zum Kommentar machen und „{ $label }“@{ $language } als Label setzen
    }
value-quoted = „{ $value }“
value-of-type = „{ $value }“ ({ $type })
fix-loses-annotations = { $count ->
    [one] Damit geht auch diese Annotation verloren: { $annotations }
   *[other] Damit gehen auch { $count } Annotationen verloren: { $annotations }
}
fix-set-ontology-iri = Ontologie-IRI setzen …
fix-change-ontology-iri = Ontologie-IRI ändern …
fix-change-version-iri = Versions-IRI ändern …
fix-create-folder = Ordner anlegen
fix-remove-catalog-entry = Eintrag in { $file } entfernen (Zeile { $line })
fix-correct-catalog-mapping = Katalogzuordnung berichtigen
fix-map-to-local-file = Einer lokalen Datei zuordnen …
fix-create-local-copy = Lokale Kopie und Zuordnung anlegen
fix-resolve-imports-from = Importe aus { $file } auflösen
fix-exclude-named = { $file } aus dem Projekt ausschließen
fix-exclude = Datei aus dem Projekt ausschließen
fix-remove-target = Ziel entfernen
fix-keep-what-rdf-reads = Behalten, was RDF liest

## Quickfixes, die nur springen

fix-go-to-entity = Zu { $entity } gehen
fix-go-to-import = Zum Import gehen
fix-go-to-file = Zur Datei gehen
fix-go-to-setting = Zur Einstellung gehen
fix-go-to-error = Zum Fehler gehen
fix-go-to-catalog-entry = Zum Katalogeintrag gehen
fix-go-to-problem = Zum Problem gehen
fix-go-to-other-file = Zur anderen Datei gehen
fix-go-to-imported-ontology = Zur importierten Ontologie gehen
fix-go-to-ontology-header = Zum Kopf der Ontologie gehen
fix-go-to-first-statement = Zur ersten Aussage gehen
fix-go-to-axiom = Zum Axiom gehen
fix-go-to-ontology-iri = Zur Ontologie-IRI gehen
fix-go-to-command-target = Zum Ziel des Befehls gehen

## Quickfixes: wonach sie fragen

prompt-license = Lizenz-IRI
prompt-label = Label @{ $language }
prompt-comment = Kommentar
prompt-ontology-iri = Ontologie-IRI
prompt-version-iri = Versions-IRI
prompt-class = Klasse
prompt-datatype = Datentyp
prompt-local-file = Lokale Ontologie-Datei

## Quickfixes: Änderungen außer Axiomen, in der Vorschau

change-version-iri = Versions-IRI: { $iri }
change-version-iri-none = Versions-IRI: keine
change-ontology-iri = Ontologie-IRI: { $iri }
change-ontology-iri-none = Ontologie-IRI: keine
change-remove-prefix = Präfix { $prefix } entfernen
change-set-prefix = Präfix { $prefix } { $namespace }
change-update-file = { $file } ändern

## Womit ein Axiom ein Sprachziel überschreitet

violation-non-atomic-class = Verwendet einen Klassenausdruck, wo nur eine Klasse erlaubt ist
violation-non-sub-class = Verwendet links in einem Unterklassenaxiom einen Klassenausdruck, den das Profil dort nicht erlaubt
violation-non-super-class = Verwendet rechts in einem Unterklassenaxiom einen Klassenausdruck, den das Profil dort nicht erlaubt
violation-class-expression = Verwendet einen Klassenausdruck, den das Profil nicht erlaubt
violation-few-classes = Verwendet einen Durchschnitt oder eine Vereinigung mit weniger als zwei Klassen
violation-few-ranges = Verwendet einen Datendurchschnitt oder eine Datenvereinigung mit weniger als zwei Wertebereichen
violation-builtin-datatype = Definiert einen eingebauten Datentyp neu
violation-non-simple-self = Verwendet die nicht einfache Eigenschaft { $entity } in einer Self-Einschränkung
violation-non-simple-cardinality = Verwendet die nicht einfache Eigenschaft { $entity } in einer Kardinalitätseinschränkung
violation-non-simple-disjoint = Macht eine nicht einfache Eigenschaft disjunkt
violation-non-simple-irreflexive = Macht eine nicht einfache Eigenschaft irreflexiv
violation-non-simple-asymmetric = Macht eine nicht einfache Eigenschaft asymmetrisch
violation-non-simple-functional = Macht eine nicht einfache Eigenschaft funktional
violation-non-simple-inverse-functional = Macht eine nicht einfache Eigenschaft invers funktional
violation-chain-cycle = Macht die Eigenschaftsketten zyklisch: { $cycle }
violation-undeclared = Verwendet nicht deklariert: { kind-lower } { $entity }
violation-punning = Deklariert { $entity } als { $kinds }
violation-reserved = Deklariert die reservierte IRI { $entity }
violation-several-literals = Verwendet eine Aufzählung von mehr als einem Literal
violation-inverse = Verwendet eine inverse Eigenschaft
violation-anonymous = Verwendet ein anonymes Individuum
violation-chain-range = Verwendet eine Eigenschaftskette, deren Obereigenschaft eine Range hat, die der letzten Eigenschaft fehlt
violation-axiom-kind = Ist ein Axiom, das das Profil nicht erlaubt ({ $why })
violation-constructs = Verwendet { $constructs }
violation-construct = { construct } ({ $letter })
violation-chain-step = { $first } → { $rest }
category-class-expression = Klassenausdruck
category-left = Links von SubClassOf
category-right = Rechts von SubClassOf
category-few-operands = Zu wenige Operanden
category-datatype-definition = Datentypdefinition
category-non-simple = Nicht einfache Eigenschaft
category-chain-cycle = Zyklus in Eigenschaftsketten
category-undeclared = Nicht deklarierte Entität
category-punning = Punning
category-reserved = Reserviertes Vokabular
category-data-enumeration = Datenaufzählung
category-inverse = Inverse Eigenschaft
category-anonymous = Anonymes Individuum
category-chain-range = Range einer Eigenschaftskette
category-axiom-kind = Art des Axioms

## Die Konstrukte in Namen von Beschreibungslogiken

construct = { $construct ->
    [S] ALC mit transitiven Rollen
    [AL] attributive Sprache
    [C] Negation komplexer Konzepte
    [U] Vereinigung von Konzepten
    [E] volle Existenzeinschränkungen
    [R] komplexe Rolleninklusionen und Rolleneigenschaften
    [H] Rollenhierarchie
    [O] Nominale
    [I] inverse Rollen
    [N] unqualifizierte Kardinalitätseinschränkungen
    [Q] qualifizierte Kardinalitätseinschränkungen
    [F] funktionale Rollen
    [Transitive] transitive Rollen
   *[D] Datentypen
    }
construct-title = { $construct ->
    [S] ALC mit transitiven Rollen
    [AL] Attributive Sprache
    [C] Negation komplexer Konzepte
    [U] Vereinigung von Konzepten
    [E] Volle Existenzeinschränkungen
    [R] Komplexe Rolleninklusionen und Rolleneigenschaften
    [H] Rollenhierarchie
    [O] Nominale
    [I] Inverse Rollen
    [N] Unqualifizierte Kardinalitätseinschränkungen
    [Q] Qualifizierte Kardinalitätseinschränkungen
    [F] Funktionale Rollen
    [Transitive] Transitive Rollen
   *[D] Datentypen
    }
construct-shown-as = Steht im Namen als { $letter }
profile-group = OWL 2 { $profile }
profile-met = Erfüllt
profile-not-met = Nicht erfüllt

## Gruppen von Regeln

rule-group-syntax = Syntax
rule-group-imports = Importe
rule-group-prefixes = Präfixe
rule-group-literals = Literale
rule-group-entities = Entitäten
rule-group-metadata = Metadaten
rule-group-catalog = Kataloge
rule-group-project = Projekt
rule-group-commands = Befehle
rule-group-modeling = Modellierung (OOPS!)
rule-group-language = Sprache

## Regeln: Titel, was sie finden, warum es ein Problem ist

rule-syntax-parse-error = Syntaxfehler
rule-syntax-parse-error-description = Ein Block eines Quelltexts, der sich nicht lesen lässt, oder eine Datei, die sich nicht laden lässt.

rule-syntax-duplicate-statement = Doppelte Aussage
rule-syntax-duplicate-statement-description = Eine Turtle-Aussage oder ein RDF/XML-Knotenelement mit demselben Text und denselben Bindungen wie eine frühere Aussage. Beide werden als dieselben Tripel gelesen, nur ist ein leerer Knoten ohne Label jedes Mal ein neuer: Die zweite Aussage erzeugt womöglich ein weiteres anonymes Individuum.

rule-import-unresolved = Nicht aufgelöster Import
rule-import-unresolved-description = Ein Import, den weder ein Katalog noch eine Projektdatei noch das Web auflöst.

rule-import-unused = Unbenutzter Import
rule-import-unused-description = Ein Import, von dem die Ontologie keine Entität verwendet.

rule-prefix-unused = Unbenutztes Präfix
rule-prefix-unused-description = Ein Präfix, mit dem keine IRI des Dokuments beginnt.

rule-prefix-duplicate-namespace = Doppelter Namensraum
rule-prefix-duplicate-namespace-description = Zwei Präfixe eines Dokuments mit demselben Namensraum.

rule-prefix-from-unresolved-import = Präfix eines nicht aufgelösten Imports
rule-prefix-from-unresolved-import-description = Ein Präfix für den Namensraum eines Imports, der sich nicht auflösen lässt.

rule-literal-no-language = Text ohne Sprache
rule-literal-no-language-description = Ein Literal einer Texteigenschaft (Label, Kommentar, Definition) ohne Sprachangabe.

rule-label-missing-language = Label fehlt in einer Sprache
rule-label-missing-language-description = Eine Entität mit Labels, aber ohne eines in einer der Inhaltssprachen des Projekts.

rule-owl-undeclared-entity = Nicht deklarierte Entität
rule-owl-undeclared-entity-description = Eine Entität, die verwendet wird, aber nirgends in der Importhülle deklariert ist.
rule-owl-undeclared-entity-why = Ohne Deklaration erkennen Werkzeuge nicht, ob die IRI eine Klasse, eine Eigenschaft oder ein Individuum benennt, Leser und Reasoner fassen sie womöglich verschieden auf, und eine vertippte IRI fällt nicht auf.

rule-owl-deprecated-usage = Veraltete Entität in Gebrauch
rule-owl-deprecated-usage-description = Eine mit owl:deprecated gekennzeichnete Entität, die in einem Axiom verwendet wird.

rule-owl-punning = Punning
rule-owl-punning-description = Eine IRI, die als Entität mehrerer Arten deklariert ist.

rule-meta-version-mismatch = Abweichende Version
rule-meta-version-mismatch-description = owl:versionInfo passt nicht zur Version in der Versions-IRI.

rule-meta-no-license = Keine Lizenz
rule-meta-no-license-description = Die Ontologie gibt keine Lizenz an.
rule-meta-no-license-why = Ohne Lizenz ist für andere nicht erkennbar, ob und wie sie die Ontologie weiterverwenden dürfen; sie wird deshalb seltener oder gegen den Willen der Autoren weiterverwendet.

rule-annotation-missing-label = Fehlendes Label
rule-annotation-missing-label-description = Eine Klasse oder Eigenschaft ohne Label.
rule-annotation-missing-label-why = Ohne Label ist nur die IRI zu sehen: Die Ontologie lässt sich schlecht lesen, durchsuchen und weiterverwenden.

rule-annotation-missing-comment = Fehlender Kommentar
rule-annotation-missing-comment-description = Eine Klasse oder Eigenschaft ohne Kommentar oder Definition.
rule-annotation-missing-comment-why = Ohne Definition lässt sich die Bedeutung nur aus dem Namen erraten, und der Begriff wird am Ende unterschiedlich verwendet.

rule-catalog-target-missing = Fehlendes Katalogziel
rule-catalog-target-missing-description = Ein Katalogeintrag, dessen Datei es nicht gibt.

rule-catalog-rewrite-target-missing = Fehlender Umschreibungsordner
rule-catalog-rewrite-target-missing-description = Eine Umschreibungsregel, deren Ordner es nicht gibt.

rule-catalog-no-local-copy = Keine lokale Kopie
rule-catalog-no-local-copy-description = Ein Import, der nur aus dem Web aufgelöst wird.

rule-catalog-shadowed = Verdeckter Katalogeintrag
rule-catalog-shadowed-description = Ein Katalogeintrag, den ein früherer unwirksam macht.

rule-project-duplicate-ontology-iri = Doppelte Ontologie-IRI
rule-project-duplicate-ontology-iri-description = Mehrere Projektdateien mit derselben Ontologie-IRI.

rule-project-duplicate-version-iri = Doppelte Versions-IRI
rule-project-duplicate-version-iri-description = Mehrere Projektdateien mit derselben Versions-IRI.

rule-project-catalog-duplicate = Doppelter Katalogeintrag
rule-project-catalog-duplicate-description = Zwei Einträge eines Katalogs ordnen dieselbe IRI verschiedenen Dateien zu.

rule-project-catalog-repeated = Wiederholter Katalogeintrag
rule-project-catalog-repeated-description = Zwei Einträge eines Katalogs ordnen dieselbe IRI derselben Datei zu; der spätere bewirkt nichts.

rule-project-catalog-conflict = Widersprüchliche Kataloge
rule-project-catalog-conflict-description = Zwei Kataloge ordnen dieselbe IRI verschiedenen Dateien zu.

rule-project-catalog-iri-mismatch = Katalogziel mit anderer IRI
rule-project-catalog-iri-mismatch-description = Ein Katalog ordnet eine IRI einer Datei zu, die eine andere Ontologie-IRI deklariert.

rule-project-import-cycle = Importzyklus
rule-project-import-cycle-description = Ontologien, die sich gegenseitig importieren, oder eine, die sich selbst importiert.

rule-project-missing-ontology-iri = Keine Ontologie-IRI
rule-project-missing-ontology-iri-description = Eine Projektdatei ohne owl:Ontology oder ohne Ontologie-IRI.
rule-project-missing-ontology-iri-why = Ohne Ontologiedeklaration und IRI können andere Ontologien sie nicht importieren, und Werkzeuge erkennen nicht, welche Ontologie die Datei enthält.

rule-project-unreadable = Unlesbare Datei
rule-project-unreadable-description = Eine Projektdatei, die sich nicht lesen lässt.

rule-project-profile-exceeded = Über das Ziel hinaus
rule-project-profile-exceeded-description = Ein Axiom, das mehr verwendet, als das Ziel seiner Ontologie oder Importhülle erlaubt (ein Profil oder der Name einer Beschreibungslogik).
rule-project-profile-exceeded-why = Das Ziel sagt, für welche Reasoner und Werkzeuge die Ontologie gedacht ist; ein Axiom darüber hinaus macht sie womöglich langsam oder unvollständig, oder sie lehnen die Ontologie ab.

rule-owl-profile-violation = Außerhalb von OWL 2 DL
rule-owl-profile-violation-description = Ein Axiom oder die Verwendung einer IRI, die OWL 2 DL nicht erlaubt.
rule-owl-profile-violation-why = DL-Reasoner nehmen nur OWL 2 DL an; außerhalb davon ist das Schließen unentscheidbar, und die meisten Werkzeuge behandeln die Ontologie als OWL 2 Full.

rule-project-target-unusable = Unbrauchbares Ziel
rule-project-target-unusable-description = Die Projekteinstellungen setzen ein Ziel für eine Datei, die das Projekt nicht hat (außerhalb von Noesis umbenannt oder gelöscht), oder eines, das weder ein Profil noch der Name einer Beschreibungslogik ist.

rule-project-language-check-failed = Sprachprüfung fehlgeschlagen
rule-project-language-check-failed-description = Eine Prüfung auf OWL 2 DL oder auf ein Profilziel ließ sich wegen eines internen Fehlers nicht berechnen; ihre Befunde fehlen womöglich bis zur nächsten Änderung.

rule-settings-invalid = Ungültige Einstellung
rule-settings-invalid-description = Eine Einstellungsdatei, die sich nicht lesen lässt, oder ein Wert, der nicht zu seiner Option passt; der Wert zählt nicht, und es gilt der der Ebene davor oder der Standardwert.

rule-settings-unknown = Unbekannte Einstellung
rule-settings-unknown-description = Ein Schlüssel in einer Einstellungsdatei, den keine Option hat, oft ein Tippfehler, oder eine Einstellungsdatei, die ein neueres Noesis geschrieben hat.

rule-project-duplicate-annotation = Doppelte Annotation
rule-project-duplicate-annotation-description = Dieselbe Annotation in mehreren Ontologien der Hülle.

rule-project-functional-annotation = Mehrere Werte einer funktionalen Annotation
rule-project-functional-annotation-description = Eine Entität mit mehreren Labels in einer Sprache.

rule-command-invalid = Ungültige Änderung
rule-command-invalid-description = Eine Änderung, die abgelehnt wurde, weil sie nicht gültig ist.

rule-command-read-only = Schreibgeschütztes Dokument
rule-command-read-only-description = Eine Änderung an einem schreibgeschützten Dokument.

rule-command-conflict = Änderung im Konflikt
rule-command-conflict-description = Eine Änderung, die für eine ältere Revision geplant wurde und mit der aktuellen im Konflikt steht.

rule-modeling-synonym-classes = Synonyme als Klassen
rule-modeling-synonym-classes-description = Benannte Klassen eines Namensraums, die als äquivalent deklariert sind: vermutlich Synonyme eines Begriffs.
rule-modeling-synonym-classes-why = Äquivalente Klassen in einem Namensraum wiederholen meist einen Begriff unter zwei Namen; die Dublette verwirrt und führt zu auseinanderlaufenden Annotationen. Ein Synonym ist besser ein zweites Label einer Klasse.

rule-modeling-is-relationship = Beziehung „is“
rule-modeling-is-relationship-description = Eine Objekteigenschaft namens „is“ statt Unterklasse, Typ oder sameAs.
rule-modeling-is-relationship-why = Ein Reasoner behandelt „is“ wie eine gewöhnliche Beziehung und folgert nichts daraus; Unterklasse, Typ oder sameAs tragen die gemeinte Bedeutung.

rule-modeling-unconnected = Unverbundenes Element
rule-modeling-unconnected-description = Eine Klasse oder Eigenschaft, die kein Axiom mit etwas verbindet.
rule-modeling-unconnected-why = Ein Element, das mit nichts verbunden ist, gibt einem Reasoner nichts und wird leicht übersehen; oft ist es übrig geblieben oder vergessen worden.

rule-modeling-wrong-inverse = Falsche Inverse
rule-modeling-wrong-inverse-description = Inverse Eigenschaften, deren Domain und Range nicht zusammenpassen.
rule-modeling-wrong-inverse-why = Inverse Eigenschaften vertauschen Domain und Range; passen diese nicht zusammen, ordnet der Reasoner Individuen den falschen Klassen zu.

rule-modeling-class-cycle = Zyklus in der Klassenhierarchie
rule-modeling-class-cycle-description = Klassen, die Unterklassen voneinander sind.
rule-modeling-class-cycle-why = Klassen, die Unterklassen voneinander sind, sind äquivalent, was selten gemeint ist; die Hierarchie sagt nicht mehr, welche allgemeiner ist.

rule-modeling-merged-concepts = Vermischte Begriffe
rule-modeling-merged-concepts-description = Eine Klasse, deren Name Begriffe mit „And“ oder „Or“ verbindet.
rule-modeling-merged-concepts-why = Eine Klasse für „A und B“ oder „A oder B“ vermischt zwei Begriffe; zwei Klassen, bei Bedarf durch Durchschnitt oder Vereinigung verbunden, lassen sich einzeln weiterverwenden.

rule-modeling-missing-disjointness = Fehlende Disjunktheit
rule-modeling-missing-disjointness-description = Eine Ontologie mit Klassen, aber ohne Disjunktheitsaxiom.
rule-modeling-missing-disjointness-why = Ohne Disjunktheit kann der Reasoner nicht bemerken, dass ein Individuum oder eine Klasse in Kategorien steht, die sich ausschließen; viele Modellierungsfehler bleiben so verborgen.

rule-modeling-missing-domain-range = Fehlende Domain oder Range
rule-modeling-missing-domain-range-description = Eine Objekt- oder Dateneigenschaft ohne Domain oder Range.
rule-modeling-missing-domain-range-why = Ohne Domain und Range sagt die Eigenschaft nichts darüber, was sie verbindet: Ein Reasoner folgert nichts aus ihrer Verwendung, und sie lässt sich auf alles anwenden.

rule-modeling-equivalent-properties-missing = Äquivalente Eigenschaften nicht deklariert
rule-modeling-equivalent-properties-missing-description = Eigenschaften mit demselben Namen oder Label in verschiedenen Namensräumen, die nicht als äquivalent deklariert sind.
rule-modeling-equivalent-properties-missing-why = Zwei gleich gemeinte Eigenschaften, die nicht als äquivalent deklariert sind, spalten die Daten: Eine Abfrage über die eine verfehlt, was mit der anderen gesagt wurde.

rule-modeling-missing-inverse = Fehlende Inverse
rule-modeling-missing-inverse-description = Eine Objekteigenschaft ohne Inverse, die nicht symmetrisch ist.
rule-modeling-missing-inverse-why = Ohne Inverse ist die Beziehung nur in einer Richtung benannt; Abfragen und Leser in der anderen Richtung müssen sie selbst ausschreiben.

rule-modeling-multiple-domains = Mehrere Domains oder Ranges
rule-modeling-multiple-domains-description = Eine Eigenschaft mit mehr als einem Domain- oder Range-Axiom: Sie bedeuten den Durchschnitt.
rule-modeling-multiple-domains-why = Mehrere Domain- oder Range-Axiome bedeuten ihren Durchschnitt, nicht ihre Vereinigung: Subjekt oder Objekt muss zu allen Klassen gehören, was meist nicht gemeint war.

rule-modeling-misused-annotation = Falsch verwendete Annotation
rule-modeling-misused-annotation-description = Ein Label, das länger als der Kommentar, ihm gleich oder leer ist, oder ein einziges Label, das sich wie eine Beschreibung liest.
rule-modeling-misused-annotation-why = Label und Kommentar haben verschiedene Aufgaben, einen kurzen Namen und eine Erklärung; bei vertauschten, gleichen oder leeren Texten fehlt die Erklärung, bei einer Beschreibung als einzigem Label der Name.

rule-modeling-miscellaneous-class = Sammelklasse
rule-modeling-miscellaneous-class-description = Eine Klasse für alles, was ihre Geschwister nicht abdecken („Other…“, „Misc…“).
rule-modeling-miscellaneous-class-why = Eine Sammelklasse hat keine eigene Bedeutung: Sie nimmt auf, was sonst nirgends passt, und ändert ihre Bedeutung mit jeder Änderung ihrer Geschwister.

rule-modeling-naming-convention = Uneinheitliche Namen
rule-modeling-naming-convention-description = Entitäten einer Ontologie, die nach verschiedenen Konventionen benannt sind.
rule-modeling-naming-convention-why = Gemischte Konventionen machen Namen schwer zu erraten und zu lesen und führen zu Beinahe-Dubletten.

rule-modeling-recursive-definition = Rekursive Definition
rule-modeling-recursive-definition-description = Eine Klasse, die in ihrer eigenen Definition vorkommt.
rule-modeling-recursive-definition-why = Eine durch sich selbst definierte Klasse gibt dem Reasoner keinen Anhalt: Die Definition sagt weniger, als sie zu sagen scheint.

rule-modeling-self-inverse = Zu sich selbst invers
rule-modeling-self-inverse-description = Eine Eigenschaft, die als Inverse von sich selbst definiert ist: Sie ist symmetrisch.
rule-modeling-self-inverse-why = Eine zu sich selbst inverse Eigenschaft ist symmetrisch; das direkt zu sagen ist klarer und wirkt nicht wie ein Versehen.

rule-modeling-inverse-of-symmetric = Inverse einer symmetrischen Eigenschaft
rule-modeling-inverse-of-symmetric-description = Eine symmetrische Eigenschaft mit einer Inversen.
rule-modeling-inverse-of-symmetric-why = Eine symmetrische Eigenschaft ist ihre eigene Inverse; eine deklarierte Inverse wird deshalb äquivalent zu ihr, was selten gemeint ist.

rule-modeling-wrong-equivalent-properties = Falsche äquivalente Eigenschaften
rule-modeling-wrong-equivalent-properties-description = Äquivalente Eigenschaften mit verschiedenen Domains oder Ranges.
rule-modeling-wrong-equivalent-properties-why = Äquivalente Eigenschaften teilen sich Domains und Ranges; sind diese verschieden, ordnet der Reasoner Individuen den Klassen beider zu.

rule-modeling-wrong-symmetric = Falsche symmetrische Eigenschaft
rule-modeling-wrong-symmetric-description = Eine symmetrische Eigenschaft, deren Domain und Range verschieden sind.
rule-modeling-wrong-symmetric-why = Jede Aussage einer symmetrischen Eigenschaft gilt auch umgekehrt, Subjekt und Objekt müssen also zu Domain und Range passen; sonst ordnet der Reasoner sie beiden Klassen zu.

rule-modeling-wrong-transitive = Falsche transitive Eigenschaft
rule-modeling-wrong-transitive-description = Eine transitive Eigenschaft, deren Domain und Range verschieden sind.
rule-modeling-wrong-transitive-why = Eine transitive Eigenschaft verbindet ein Subjekt mit Objekten weiter hinten in der Kette; bei verschiedener Domain und Range folgert der Reasoner falsche Klassenzugehörigkeiten.

rule-modeling-equivalent-classes-missing = Äquivalente Klassen nicht deklariert
rule-modeling-equivalent-classes-missing-description = Klassen mit demselben Label in verschiedenen Namensräumen, die nicht als äquivalent deklariert sind.
rule-modeling-equivalent-classes-missing-why = Gleich gemeinte Klassen in verschiedenen Namensräumen, die nicht als äquivalent deklariert sind, spalten die Daten: Eine Abfrage über die eine verfehlt die Individuen der anderen.

rule-modeling-same-label = Gleiches Label
rule-modeling-same-label-description = Mehrere Klassen mit demselben Label in einer Sprache, die nicht als äquivalent deklariert sind.
rule-modeling-same-label-why = Klassen mit demselben Label lassen sich nicht auseinanderhalten: In Listen, Suchergebnissen und Dokumentation sehen sie gleich aus.

rule-modeling-single-property-chain = Kette aus einer Eigenschaft
rule-modeling-single-property-chain-description = Eine Eigenschaftskette aus nur einer Eigenschaft.
rule-modeling-single-property-chain-why = Eine Kette aus einer Eigenschaft sagt nur, dass diese eine Untereigenschaft der anderen ist; ein SubPropertyOf-Axiom sagt das unmittelbar.

rule-modeling-iri-file-extension = Dateiendung in der Ontologie-IRI
rule-modeling-iri-file-extension-description = Eine Ontologie-IRI, die mit einer Dateiendung wie .owl endet.
rule-modeling-iri-file-extension-why = Die IRI benennt die Ontologie, nicht eine Datei in einem Format; mit einer Endung wird sie falsch, wenn sich Format oder Ort ändern, und der Server kann keine anderen Formate anbieten.

rule-modeling-not-on-web = Ontologie nicht im Web
rule-modeling-not-on-web-description = Die Ontologie-IRI liefert weder die Ontologie noch ihre Dokumentation.
rule-modeling-not-on-web-why = Andere können die Ontologie nicht unter ihrer IRI nachschlagen: Werkzeuge, die Importe auflösen, und Leser, die Links folgen, finden nichts.

rule-modeling-namespace-hijacking = Begriff in fremdem Namensraum
rule-modeling-namespace-hijacking-description = Ein Begriff im Namensraum einer anderen Ontologie, den diese nicht definiert.
rule-modeling-namespace-hijacking-why = Ein Begriff im Namensraum einer anderen Ontologie sieht aus, als gehöre er zu ihr, obwohl sie ihn nicht definiert; andere verlassen sich womöglich auf eine Bedeutung, die er nie hatte.

## Felder: warum eine Eingabe nicht übernommen wird

field-document-gone = Das Dokument ist nicht mehr geladen
field-row-gone = Die Zeile gibt es nicht mehr
field-takes-text = Dieses Feld nimmt einen Text
field-takes-annotation = Dieses Feld nimmt eine Annotation
field-takes-prefix = Dieses Feld nimmt ein Präfix
field-property-unknown = Die Eigenschaft als Namen mit Präfix oder als <IRI> eingeben; das Präfix ist nicht bekannt
field-no-language-tag = { $tag } ist kein Sprachkürzel (BCP 47)
field-datatype-not-absolute = { $datatype } ist keine absolute IRI
field-anonymous = Anonyme Individuen lassen sich nicht eintippen
field-anonymous-type = Ein anonymes Individuum hat keinen Werttyp
field-iri-invalid = { $text } ist keine gültige IRI; als <IRI> oder als Namen mit Präfix eingeben
field-type-iri = Die IRI als Namen mit Präfix oder als <IRI> eingeben
field-not-in-place = Diese Zeile lässt sich nicht hier bearbeiten
field-type-absolute-iri = Eine absolute IRI eingeben
field-annotation-gone = Die Annotation gibt es nicht mehr
field-nesting = Annotationen lassen sich höchstens drei Ebenen tief schachteln
check-no-current-ontology = Keine Arbeitsontologie; in der Statusleiste eine wählen
field-group-closed = Dieser Gruppe lässt sich nichts hinzufügen
field-no-characteristic = Kein Merkmal der Eigenschaft
field-nothing-to-add = Hier lässt sich nichts hinzufügen
field-type-prefix = Einen Präfixnamen eingeben
field-prefix-exists = Das Präfix { $prefix } gibt es schon; in seiner Zeile bearbeiten
field-prefix-invalid = { $name } ist kein Präfixname
field-namespace-reserved = XML hält diesen Namensraum für ein eigenes Präfix frei

## Rückgängig-Schritte: was sie taten

undo-delete-row = Löschen
undo-edit = { $name } bearbeiten
undo-edit-import = Import { $iri } bearbeiten
undo-delete-annotation = Annotation löschen
undo-edit-annotation = Annotation bearbeiten
undo-add-annotation = Annotation hinzufügen
undo-add-to = { $name } zu { $entity } hinzufügen
undo-make-characteristic = { $entity }: { $characteristic } setzen
undo-unmake-characteristic = { $entity }: { $characteristic } aufheben
undo-add = { $name } hinzufügen
undo-add-import = Import { $iri } hinzufügen
undo-add-general-class-axiom = Allgemeines Klassenaxiom hinzufügen
undo-edit-ontology-iri = Ontologie-IRI bearbeiten
undo-edit-version-iri = Versions-IRI bearbeiten
undo-delete-prefix = Präfix { $prefix } löschen
undo-edit-prefix = Präfix { $prefix } bearbeiten
undo-add-prefix = Präfix { $prefix } hinzufügen
error-axioms-there = { $file } hat { $count ->
    [one] das Axiom
   *[other] diese Axiome
    } schon
undo-copy-axioms = { $count ->
    [one] Axiom
   *[other] { $count } Axiome
    } nach { $file } kopieren
undo-move-annotation = Annotation verschieben
undo-move-import = Import verschieben
undo-move-general-class-axiom = Allgemeines Klassenaxiom verschieben
undo-move-prefix = Präfix verschieben
undo-move = Verschieben

## Prüfungen vor einer Änderung

check-settings-namespace = Der Namensraum { $namespace } der Einstellungen nennt kein bekanntes Präfix
check-read-only = { $file } ist schreibgeschützt
check-no-namespace = { $file } hat weder IRI noch Standardpräfix; die vollständige IRI angeben
check-name-missing = Einen Namen eingeben
check-entity-exists = { $entity } gibt es schon in { $file }
check-entity-numbered = { $entity } gibt es schon in { $file }; die neue heißt { $new }
check-no-first-id = Die Einstellungen nennen keine erste ID für { $file }
check-range-full = In deinem Bereich { $range } ist keine Nummer mehr frei
check-range-unread = Dein Nummernbereich ist nicht lesbar; die Einstellungen prüfen
check-digits-used-up = Nach { $last } ist keine Nummer mehr frei; die erste ID braucht mehr Stellen
check-target-unclear = { $name } in den Einstellungen nennt keine eindeutige geladene Ontologie; eine wählen
check-name-lost = Der Name geht verloren: Labels sind aus
check-no-creator = Kein Ersteller wird angegeben: In deinen Einstellungen fehlt deine IRI
error-no-time = { $time } ist keine Zeit in UTC
check-punning = { $entity } ist in { $file } schon { kind-a } (Punning)
error-parent-kind = { $parent } kann nicht übergeordnet sein (verlangt: { kind-title })
check-iri-not-absolute = Die IRI ist keine absolute IRI
check-namespace-not-absolute = Der Namensraum { $namespace } ist keine absolute IRI
check-name-characters = Der Name hat Zeichen, die eine IRI nicht nimmt
error-nothing-to-make = Nichts anzulegen
undo-new-entity = { kind-title } { $entity } anlegen
error-ontology-not-editable = Die Ontologie lässt sich nicht ändern
error-declared-already = Die Ontologie deklariert sie schon
undo-declare = { $entity } in { $file } deklarieren
error-axiom-gone = Ein Axiom gibt es nicht mehr
check-ontology-iri-stays = Die Ontologie-IRI gehört zu ihrem Dokument und lässt sich nicht verschieben
check-import-cycle = Der Import von { $name } in { $file } schließt einen Importzyklus
check-not-importable = { $name } hat keine Ontologie-IRI und lässt sich nicht importieren; Entitäten, die es deklariert, bleiben in { $file } undeklariert
check-nothing-to-move = Nichts zu verschieben: die Axiome sind schon in { $file }
undo-move-axioms = { $count ->
    [one] Axiom
   *[other] { $count } Axiome
    } nach { $file } verschieben
check-read-only-stays = { $file } ist schreibgeschützt; { $count ->
    [one] das Axiom darin bleibt
   *[other] die { $count } Axiome darin bleiben
    }
check-nothing-to-delete-entities = In keiner bearbeitbaren Ontologie etwas zu löschen
undo-delete-entity = { kind-title } { $entity } löschen
undo-delete = { $name } löschen
undo-delete-entities = { $count } Entitäten löschen
error-no-hierarchy = { kind-plural-title } haben keine Hierarchie
error-below-itself = { $entity } kann nicht unter sich selbst oder einen Nachfahren
error-other-kind = { $entity } ist von anderer Art (verlangt: { kind-title })
error-below-in-read-only = { $entity } steht im schreibgeschützten { $file } unter { $parent }
error-below-by-other-axiom = { $entity } steht durch ein anderes Axiom (eine Äquivalenz oder einen Durchschnitt) unter { $parent }; in der Ansicht bearbeiten
error-below-already = { $entity } steht schon unter { $parent }
error-current-read-only = Die Arbeitsontologie { $file } ist schreibgeschützt
error-nothing-changes = Es ändert sich nichts
undo-one = { $name }
undo-entities = { $count } Entitäten
undo-add-under = { $what } unter { $parent } hinzufügen
undo-move-under = { $what } unter { $parent } verschieben
undo-move-to-top = { $what } auf die oberste Ebene verschieben
check-name-separator = Ein Name enthält weder / noch \
check-folder-outside = Der Ordner liegt nicht im Projekt
check-file-exists = { $file } gibt es schon
check-still-open = { $file } ist noch offen, obwohl die Datei weg ist; speichern oder den Tab schließen
check-ontology-iri-not-absolute = Die Ontologie-IRI ist keine absolute IRI
error-new-file-not-written = Die neue { $format }-Datei lässt sich nicht schreiben: { $why }
undo-new-file = { $what ->
    [Ontology] Ontologie
    [Folder] Ordner
    [Catalog] Katalog
   *[File] Datei
    } { $name } anlegen
check-gone = { $file } ist nicht mehr da
check-outside = { $file } liegt nicht im Projekt
check-nothing-to-delete = Nichts zu löschen
names-more = { $count } weitere

## Was das Löschen von Dateien bedeutet

note-unsaved-lost = Die ungespeicherten Änderungen gehen verloren.
note-current-ontology = Es ist die Arbeitsontologie; danach gibt es keine.
note-declares = Sie deklariert { $count ->
    [one] { $count } Entität
   *[other] { $count } Entitäten
    }.
note-become-undeclared = { $count ->
    [one] { $count } nur hier deklarierte Entität wird in anderen Dateien noch verwendet und ist
   *[other] { $count } nur hier deklarierte Entitäten werden in anderen Dateien noch verwendet und sind
    } danach undeklariert: { $names }.
note-imported = { $files } { $count ->
    [one] importiert
   *[other] importieren
    } sie ({ $iri }); der Import wird neu aufgelöst, aus dem Web oder gar nicht.
note-catalog-unused = Derzeit löst kein Import des Projekts darüber auf.
note-imports-affected = { $count ->
    [one] { $count } Import
   *[other] { $count } Importe
    } in { $files ->
    [one] { $files } Ontologie
   *[other] { $files } Ontologien
    } { $count ->
    [one] hängt davon ab. Nach dem Löschen versucht Noesis, ihn erneut aufzulösen.
   *[other] hängen davon ab. Nach dem Löschen versucht Noesis, sie erneut aufzulösen.
    }
note-catalog-used = Der Import von { $iri } in { $files } löst darüber auf; er wird neu aufgelöst, aus einem anderen Katalog, dem Web oder gar nicht.
note-project-settings = Das sind die Projekteinstellungen: Name, Inhaltssprachen, Darstellung und die Regeln für neue Entitäten gehen auf ihre Standardwerte zurück.
note-holds = Er enthält { $count ->
    [one] { $count } Datei
   *[other] { $count } Dateien
    }.
note-of-file = { $file }: { $note }
note-gone-stays-open = { $file }: Die Datei ist schon weg; sie bleibt ungespeichert offen.
note-nothing-depends = Keine andere Datei hängt davon ab.
check-cannot-keep = Enthält einen Link oder einen Namen, der kein UTF-8 ist und sich nicht fürs Rückgängigmachen aufheben lässt; außerhalb von Noesis löschen
check-too-large = Mehr als 64 MB: zu groß zum Aufheben fürs Rückgängigmachen; außerhalb von Noesis löschen
undo-delete-files = { $count } Dateien löschen

## Schritte an Dateien, die scheitern

error-link-not-kept = { $file } ist ein Link, der sich nicht fürs Rückgängigmachen aufheben lässt
error-name-not-kept = { $file } enthält { $name }, dessen Name sich nicht fürs Rückgängigmachen aufheben lässt
error-in-trash = { $file } liegt im Papierkorb und kommt nur als Ganzes zurück
error-trash-missing = { $file } liegt im Papierkorb, der nicht erreichbar ist
error-gone-from-trash = { $file } liegt nicht mehr im Papierkorb
error-not-restored = { $file } lässt sich nicht aus dem Papierkorb zurückholen: { $why }
error-trash-refused = Der Papierkorb hat { $file } abgelehnt. Ohne Rückgängig gäbe es keinen Weg zurück, daher bleibt alles an seinem Ort ({ $why })
error-trash-untracked = { $file } liegt im Papierkorb, der aber nicht sagen kann, wo. Alles andere wurde zurückgelegt; { $file } von Hand aus dem Papierkorb holen ({ $why })
error-trash-refused-too-large = { $file }: vom Papierkorb abgelehnt und zu groß zum Aufheben fürs Rückgängigmachen
error-too-large-to-keep = { $file } ist zu groß zum Aufheben fürs Rückgängigmachen
undo-merge = Externe Änderungen zusammenführen

## Aufgaben: Titel, Schritte und Fehler

task-load = { $file } laden
task-fetch = { $iri } abrufen
task-step-of = { $step } · { $ended } von { $count }

## Fehler

error-tasks = Die Aufgabenverwaltung lässt sich nicht starten: { $why }
error-stopped = Der Kern läuft nicht mehr
error-cancelled = Abgebrochen
error-source-mapping = Der Quelltext von { $doc } ließ sich nicht vorbereiten: { $why }
error-reload = Neu laden ist gescheitert: { $why }
error-no-project = Es ist kein Projekt offen
error-no-project-settings = Ein als einzelne Datei geöffnetes Projekt hat keine Projekteinstellungen
error-settings = Einstellungen: { $why }
error-already-open = Es ist schon ein Projekt offen
error-unsaved-changes = { $count ->
    [one] { $count } Dokument hat
   *[other] { $count } Dokumente haben
    } ungespeicherte Änderungen
error-not-loaded = { $file } ist nicht geladen
error-unknown-entity = Kein geladenes Dokument nennt <{ $iri }>
error-unknown-task = Die Aufgabe { $id } gibt es nicht, oder sie lässt sich nicht abbrechen
error-syntax = { $file } hat einen Syntaxfehler in Zeile { $line }; erst beheben
error-not-writable = { $file } lässt sich nicht als { $format } schreiben: { $why }
error-encoding = { $file } ist als { $encoding } gespeichert; Noesis schreibt nur UTF-8 und US-ASCII
error-read-only = { $file } ist schreibgeschützt
error-rows-in-own-order = Zeilen lassen sich nur verschieben, solange sie wie im Dokument stehen.
error-io = { $file }: { $why }
system-not-found = das gibt es nicht
system-denied = der Zugriff ist verweigert
system-unreachable = das Laufwerk oder der Netzordner ist nicht erreichbar
system-in-use = ein anderes Programm verwendet das gerade
system-full = es ist kein Platz mehr frei
system-read-only = das Laufwerk ist schreibgeschützt
system-no-folder = das ist kein Ordner
error-outside-project = { $file } liegt nicht im Projektordner
error-not-found = { $file } gibt es nicht
error-not-utf8 = { $file } ist kein UTF-8-Text
error-binary = { $file } ist eine Binärdatei
error-too-large = { $file } hat { $size } Bytes, mehr als der Text-Tab öffnet
error-no-project-path = { $link } ist kein relativer Pfad zu einer Datei im Projekt
error-link-to-folder = { $link } führt zu einem Ordner. Hier lassen sich nur Dateien öffnen.
error-no-image = { $file } ist kein Bild, das Noesis anzeigen kann (PNG, JPEG, GIF, WebP oder SVG)
error-image-too-large = { $file } ist größer als 10 MB
error-markdown-too-large = Dieses Dokument ist zu groß für die Vorschau. Der Quelltext lässt sich weiterhin bearbeiten.
error-rollback = { $why }; nicht zurückgelegt: { $files }
error-changed-on-disk = { $file } hat sich auf der Platte geändert
error-exists = { $file } gibt es schon
error-preview-changed = Seit der Vorschau geändert; noch einmal ansehen
error-missing-declarations = { $format } braucht Deklarationen von { $iris }
error-open = { $file } lässt sich nicht öffnen: { $why }
error-no-cache-folder = Es gibt keinen Cache-Ordner; einen angeben
error-settings-newer = { $file } hat Version { $version } und stammt von einem neueren Noesis; die Datei wird nicht geändert

## Warum eine Datei nicht gespeichert wird

save-unknown = { $doc } gibt es nicht
save-rewrite = Speichern schreibt die { $format }-Datei von { $doc } in neuem Layout; das braucht eine Bestätigung
save-encoding = { $doc } ist als { $encoding } gespeichert; Noesis speichert nur UTF-8 und US-ASCII
save-character = { $file } deklariert { $encoding }, das „{ $character }“ nicht darstellen kann; UTF-8 deklarieren oder das Zeichen weglassen
save-changed = { $file } wurde von einem anderen Programm geändert
save-deleted = { $file } wurde von einem anderen Programm gelöscht oder verschoben
save-io = { $file } lässt sich nicht speichern: { $why }
save-no-writer = { $format }-Dokumente werden aus ihrem Quelltext gespeichert, nicht neu geschrieben
save-writer-failed = Horned-OWL kann das Dokument nicht als { $format } schreiben: { $why }
save-malformed = { $component } lässt sich nicht als { $format } speichern ({ $why }); berichtigen oder löschen
save-lost = { $format } kann nicht darstellen: { $components }
save-unreadable = Das geschriebene { $format } liest sich nicht zurück: { $why }

## Warum der Kern eine Änderung ablehnt

refused-invalid = Ungültig: { $why }
refused-read-only = { $doc } ist schreibgeschützt ({ $reasons })
refused-read-only-documents = Schreibgeschützt: { $documents }
read-only-reason = { $reason ->
    [OutsideProject] außerhalb des Projekts
    [WriteProtected] Schreibschutz der Datei
   *[LockedBySetting] durch eine Einstellung gesperrt
    }
refused-conflict = Neuere Änderungen stehen im Konflikt damit ({ $changes })
refused-history = Es gibt zu viele neuere Änderungen, um einen Konflikt auszuschließen
refused-history-in = Es gibt zu viele neuere Änderungen, um einen Konflikt in { $files } auszuschließen
refused-revision = Sie beruht auf einem Stand des Projekts, den es nicht gibt
refused-source-pending = Der Quelltext von { $doc } wird noch zugeordnet
conflict-entry = der Eintrag in { $file } lautet jetzt „{ $entry }“
conflict-entries-removed = { $count ->
    [one] der Eintrag wurde
   *[other] { $count } Einträge wurden
    } aus { $file } entfernt
conflict-header = der Kopf von { $file } hat jetzt die Ontologie-IRI <{ $iri }>
conflict-header-version = der Kopf von { $file } hat jetzt die Ontologie-IRI <{ $iri }> und die Versions-IRI <{ $version }>
conflict-header-none = der Kopf von { $file } hat jetzt keine Ontologie-IRI
conflict-prefix = das Präfix { $prefix } in { $file } steht jetzt für <{ $namespace }>
conflict-prefix-removed = das Präfix { $prefix } wurde aus { $file } entfernt
conflict-text = der Text von { $file } wurde geändert
conflict-file-closed = die Datei ist nicht mehr geöffnet
conflict-more = { $count } weitere { $count ->
    [one] Änderung
   *[other] Änderungen
    }
invalid-no-document = Es gibt kein Dokument { $doc }
invalid-no-component = Es gibt keine Komponente { $id }
invalid-key-in-use = { $id } hat schon eine Komponente
invalid-key-not-issued = { $id } wurde nie vergeben
invalid-duplicate = Eine gleiche Komponente gibt es schon als { $id }
invalid-several-ontology-ids = Das Dokument hat schon eine Ontologie-ID ({ $id })
invalid-ontology-id-stays = { $id } ist eine Ontologie-ID und lässt sich nicht verschieben
invalid-same-document = { $id } ist schon im Zieldokument
invalid-prefix-name = { $prefix } ist kein gültiger Präfixname
invalid-iri = <{ $iri }> ist keine absolute IRI
invalid-not-writable = Die Änderung lässt sich nicht in den Text von { $doc } schreiben: { $why }
invalid-no-source = { $doc } hat keinen Quelltext
invalid-input-language = Eingaben im { $language }-Quelltext von { $doc } werden nicht unterstützt
invalid-text-edits = Ungültige Textänderungen für { $doc }: { $why }
invalid-missing-declarations = { $format } braucht Deklarationen von { $iris } in { $doc }
invalid-declaration-used = { $format } braucht in { $doc } die Deklarationen von { $iris }, die die Änderung entfernt
invalid-unknown-prefix = { $doc } deklariert kein Präfix { $prefix }
malformed-operands = { $construct } braucht mindestens { $min } Operanden, gefunden: { $found }
malformed-version = Eine Versions-IRI braucht eine Ontologie-IRI
malformed-annotated = { $construct } kann keine eigenen Annotationen tragen
text-syntax = der Text hat einen Syntaxfehler in Zeile { $line }
text-not-located = die Komponente ist im Text nicht zu finden: { $why }
text-no-form = die Komponente lässt sich in dieser Syntax nicht schreiben: { $why }
text-no-order = Umordnen braucht Turtle oder RDF/XML: { $format } schreibt in kanonischer Reihenfolge
text-needs-declaration = der Frame von { $entity } braucht seine Deklaration
text-ambiguous-prefix = das Präfix { $prefix } ist mehrfach deklariert
text-partial = die Änderung betrifft nur einen Teil einer verschachtelten Struktur: { $why }
text-check = der geschriebene Text passt nicht zum Modell: { $why }
text-reads-differently = RDF kann diese Axiome nicht unverändert darstellen: { $components }; der Text würde gelesen als: { $read }. Die Axiome ändern oder in einem Format halten, das sie darstellt (Functional Syntax, OWL/XML)
text-reads-nothing = nichts
text-changes-elsewhere = die Änderung ließe Zeile { $line } anders lesen
text-used-elsewhere = { $entity } dient im Frame in Zeile { $line } als { $kind ->
    [Class] Klasse
    [Datatype] Datentyp
    [ObjectProperty] Objekteigenschaft
   *[DataProperty] Dateneigenschaft
    }; erst diese Verwendung ändern
input-revisions = die Quelltexte sind bei { $sources }, das Modell bei { $model }
input-edits = ungültige Textänderungen: { $why }
input-unreadable = der Text ist nicht lesbar: { $why }
input-language = Eingaben im { $language }-Quelltext werden nicht unterstützt
list-semicolon = { $first }; { $rest }
undo-map-source = Quelltext zuordnen
undo-external-change = Änderung von außen
undo-save = Speichern
task-read-input = Eingabe in { $file } lesen
undo-typing = Tippen
error-decision-gone = Die Änderung, die auf eine Entscheidung wartet, gibt es nicht mehr
error-no-web-import = { $address } ist kein Import aus dem Web
error-file-step-gone = Den Schritt an den Dateien gibt es nicht mehr
error-still-open = { $file } ist noch offen, obwohl die Datei weg ist; erst den Tab schließen
error-done-not-undoable = „{ $step }“ ist erledigt, aber das Projekt wurde inzwischen geschlossen: Rückgängig ist nicht möglich
undo-set-current = Arbeitsontologie festlegen
error-copy-only-web = Kopieren lässt sich nur eine Ontologie aus dem Web
error-catalog-outside = Ein Katalog außerhalb des Projekts leitet den Import ins Web
undo-copy-to-project = { $name } ins Projekt kopieren
task-refresh = { $address } neu abrufen
task-ask-servers = Neuere Fassungen von { $count ->
        [one] einem Import
       *[other] { $count } Importen
    } aus dem Web erfragen
error-offline-cached = Offline; die Kopie im Cache bleibt
task-copy = { $what ->
    [Items] { $count ->
        [one] 1 Eintrag
       *[other] { $count } Einträge
    }
   *[Files] { $count ->
        [one] 1 Datei
       *[other] { $count } Dateien
    }
    } kopieren
undo-close-project = { $name } schließen
task-add-loaded = Geladene Ontologien ins Modell übernehmen
task-open = { $name } öffnen
task-reload = { $name } neu laden
undo-close = Schließen
undo-settings-follow = Einstellungen folgen verschobenen Dateien
error-settings-change-gone = Die Änderung der Einstellungen gibt es nicht mehr
error-merge-no-base = Zu { $file } gibt es keine gelesene oder geschriebene Fassung zum Zusammenführen
task-merge = { $name } zusammenführen
task-check = { $file } prüfen
error-unreadable = { $file } ist nicht lesbar: { $why }
error-merge-other-format = { $file } hat jetzt ein anderes Format oder eine andere Kodierung; die Datei übernehmen oder die eigene Fassung behalten
task-compare = { $file } vergleichen
error-merge-stale = { $file } wurde beim Zusammenführen gespeichert oder neu gelesen; noch einmal zusammenführen
error-merge-unread = Der eigene Text von { $file } hat einen Syntaxfehler in Zeile { $line }, den das Zusammenführen verlöre; erst beheben oder rückgängig machen
error-merge-malformed = { $file } wurde nicht zusammengeführt: die Datei enthält { $component }, das fehlerhaft ist ({ $why }); dort berichtigen oder die Datei übernehmen
error-not-merged = Nicht zusammengeführt: { $files }
task-save = { $file } speichern
task-save-documents = { $count } Dokumente speichern
error-no-hash = { $hash } ist kein Hash einer Datei
error-no-findings = Keine Befunde
error-rule-set-here = „{ $rule }“ ist in { $file } festgelegt, den Einstellungen dieses Rechners, die mehr zählen als die des Projekts. Erst dort zurücksetzen.
error-no-rule = Es gibt keine Regel { $rule }
error-no-problem = Es gibt kein Problem { $id }
undo-enable-rule = Regel { $rule } einschalten
undo-disable-rule = Regel { $rule } ausschalten
undo-suppress = { $rule } unterdrücken
undo-unsuppress = { $rule } nicht mehr unterdrücken
undo-remove-targets = Sprachziele entfernen
undo-set-targets = Sprachziele { $targets } festlegen
error-targets-with = Sprachziele: { $why }
error-no-target = Kein Profil und kein Name einer Beschreibungslogik: { $why }
undo-change-setting = { $key } ändern
undo-change-settings = Einstellungen ändern
suppression-place-file = Ganze Datei
suppression-place-prefix = Präfix { $prefix }
suppression-place-default-prefix = Standardpräfix
suppression-place-import = Import { $ontology }
suppression-place-entity = { $entity }
suppression-place-ontology-iri = Ontologie-IRI
suppression-place-version-iri = Versions-IRI
suppression-place-ontology = Ontologie
suppression-place-this-axiom = { $axiom }
suppression-place-in-axiom = { $entity } in { $axiom }
suppression-place-axiom = Ein Axiom
suppression-place-other = { $place }
suppression-stale-rule = Die Regel gibt es nicht
suppression-stale-file = Die Datei gibt es nicht mehr
suppression-stale-place = Diese Stelle gibt es nicht mehr
error-several-problems = { $id } bezeichnet mehrere Probleme
error-fix-only-jumps = Der Quickfix springt nur an eine Stelle
error-fix-changes-nothing = Der Quickfix ändert nichts
error-no-construct = Es gibt kein Konstrukt { $letter }
error-window-closed = Das Fenster ist geschlossen
source-rdf-xml = RDF/XML ist in der Quelltextansicht schreibgeschützt; im strukturierten Editor bearbeiten, der Text folgt
source-preparing = Der Quelltext wird vorbereitet
error-editor-closed = Der Quelltexteditor ist geschlossen
source-stale = Der Text im Editor ist älter als der des Kerns
source-edits-misfit = Die Eingaben passen nicht zum Text
source-none = Das Dokument hat keinen Quelltext
source-collision = Der Text hat sich dort geändert, wo getippt wurde
source-keeps-changing = Der Text ändert sich ständig
source-read-only = Das Dokument ist schreibgeschützt
source-mapping = Der Quelltext wird zugeordnet; danach lässt er sich bearbeiten
source-not-prepared = Der Quelltext ließ sich nicht vorbereiten: { $why }; das Dokument lässt sich nicht ändern
source-no-text = { $format }-Dateien haben in Noesis keinen Quelltext; beim Speichern werden sie neu geschrieben

## Die Quelltextansicht

task-index-entities = Entitäten indizieren
task-check-problems = Ontologien auf Probleme prüfen
task-index-model = Modell indizieren
task-check-model = Modell prüfen
task-collect-problems = Probleme zusammenstellen
task-check-targets = Sprachziele prüfen
task-check-simple = Einfache Eigenschaften und Deklarationen prüfen
task-check-web = Ontologie-IRIs im Web prüfen
task-locate-problems = Probleme in Quelltexten verorten
task-find-residual = RDF-Aussagen ohne Axiom suchen
task-read = { $file } lesen
task-index-axioms = Axiome von { $file } indizieren, um offene Zeilen wiederherzustellen
task-expressivity = Ausdrucksstärke von { $name } bestimmen
task-expressivity-imports = Ausdrucksstärke der Importe von { $name } bestimmen
task-explain-language = Sprache von { $name } erklären
task-map-sources = Quelltexte zuordnen
task-find-blocks = Blöcke für die Farben suchen
error-core-shut-down = Der Kern wurde beendet
error-source-not-taken = Der Schreiber hat den Quelltext nicht übernommen
error-source-unparsed = Der Quelltext ist nicht lesbar
error-mapping-panicked = Die Zuordnung ist abgestürzt
task-map-source = { $file } zuordnen
error-task-not-ended = Die Aufgabe endete nicht
error-task-no-result = Die Aufgabe lieferte kein Ergebnis
error-task-result-taken = Das Ergebnis der Aufgabe wurde schon abgeholt
error-no-user-settings = Es gibt keine Benutzereinstellungen
error-no-user-settings-to-change = Es gibt keine Benutzereinstellungen zu ändern
error-setting-value = Das ist kein Wert für { $key }
error-no-setting = Noesis hat keine Einstellung { $key }
error-setting-layer = { $key } lässt sich auf dieser Ebene nicht setzen
error-other-project = Das Projekt, für das dies gedacht war, ist nicht mehr offen
error-choose-local-file = Eine lokale Ontologiedatei wählen
error-fix-needs-value = Der Quickfix braucht einen Wert
error-no-iri-nor-name = { $value } ist weder eine IRI noch ein Name mit bekanntem Präfix
error-problem-no-place = Das Problem hat keine Stelle
error-problem-unnamed-place = Die Stelle dieses Problems lässt sich nicht benennen; in der Datei unterdrücken
detail-command = Befehl { $command }: { $why }
refused-stale = { $doc } hat sich geändert, seit die Datei neu gelesen wurde

## Eigenschaften von Eigenschaften

characteristic-functional = Funktional
characteristic-inverse-functional = Invers funktional
characteristic-transitive = Transitiv
characteristic-symmetric = Symmetrisch
characteristic-asymmetric = Asymmetrisch
characteristic-reflexive = Reflexiv
characteristic-irreflexive = Irreflexiv
undo-delete-prefixes = { $count } Präfixe löschen
undo-change-value-types = { $count ->
    [one] Werttyp ändern
   *[other] { $count } Werttypen ändern
    }
undo-delete-rows = { $count ->
    [one] Zeile löschen
   *[other] { $count } Zeilen löschen
    }
undo-remove-declaration = Deklaration aus { $name } entfernen
undo-delete-import = Import <{ $iri }> löschen

## Felder mit einem Ausdruck: warum er sich nicht lesen lässt

entry-no-form = Diese Gruppe hat keine Manchester-Form zum Bearbeiten
entry-empty = Ausdruck eingeben
entry-annotations = Annotationen gehören nicht zum Ausdruck; am Axiom hinzufügen
entry-other-frames = Ausdruck ohne Rahmen anderer Entitäten eingeben
entry-nothing = Der Text ergibt kein Axiom
entry-several = Einen einzelnen Ausdruck eingeben; eine Liste ergibt mehrere Axiome
entry-other-group = Der Text ergibt ein Axiom einer anderen Gruppe
entry-no-class-expression = Klassenausdruck erwartet
entry-no-operator = Zwischen Klassenausdrücken 'SubClassOf' oder 'EquivalentTo' verwenden
entry-not-compound = Ein allgemeines Klassenaxiom braucht zusammengesetzte Klassenausdrücke
entry-syntax = Syntaxfehler bei { $token }
entry-incomplete = Syntaxfehler: der Ausdruck ist unvollständig
entry-undefined-prefix = Nicht definiertes Präfix { $prefix }

## Axiome aus einem schreibgeschützten Dokument verschieben

check-read-only-move = { $name } ist schreibgeschützt; die Axiome lassen sich nicht verschieben (stattdessen kopieren)

## Was in einer Einstellungsdatei falsch ist

setting-unreadable = Die Einstellungsdatei ist nicht lesbar: { $why }.
setting-no-utf8 = Die Einstellungsdatei ist kein UTF-8-Text; ihre Werte zählen nicht.
setting-no-toml = Die Einstellungsdatei ist kein gültiges TOML ({ $why }); ihre Werte zählen nicht.
setting-newer = Die Einstellungsdatei hat Version { $version } und stammt von einem neueren Noesis. Was diese Version kennt, zählt; sie ändert die Datei nicht.
setting-version = `version` muss eine ganze Zahl ab 1 sein.
setting-documents = `documents` muss eine Tabelle von Dokumenten sein.
setting-document = Der Eintrag des Dokuments { $name } muss eine Tabelle sein.
setting-level = { $key } lässt sich { $layer ->
    [Default] als Vorgabe
    [User] in den Benutzereinstellungen
    [Project] in den Projekteinstellungen
    [ProjectLocal] in den lokalen Projekteinstellungen
   *[Document] für ein einzelnes Dokument
    } nicht setzen.
setting-none = Noesis hat keine Einstellung { $key }.
setting-form = { $key } muss { $form } sein.
setting-entries = Die Einträge von { $key } müssen Texte sein.
setting-entry = { $name } in { $key } muss { $form } sein.
setting-no-file = Ein Eintrag von { $key } braucht `file`.
setting-second-file = Ein zweiter Eintrag von { $key } für { $file } zählt nicht.
setting-relative-cache-folder = { $key } muss ein absoluter Pfad sein; bis dahin gilt der Cache-Ordner des Benutzerkontos.
setting-no-name-source = { $entry } in { $key } nennt keine Quelle: `fragment`, `prefixed`, `iri` oder eine Eigenschaft, auf Wunsch mit `@` und einem Sprachkürzel, `project`, `interface`, `system` oder `*`.
setting-names-no-property = { $property } in { $key } nennt keine Annotationseigenschaft: eine vollständige IRI oder ein Name wie `rdfs:label` oder `skos:definition`.
setting-no-language = { $tag } in { $key } ist kein Sprachkürzel wie `en` oder `de-CH`.
setting-no-namespace = { $namespace } in { $key } ist kein Namensraum: `ontology`, eine absolute IRI oder ein Präfix wie `ex:`.
setting-no-iri = { $iri } in { $key } ist keine absolute IRI wie `https://orcid.org/0000-0002-1825-0097`.
setting-no-first-id = { $text } in { $key } ist keine erste ID wie `MFG_0000001`.
setting-no-range = { $text } in { $key } ist kein Bereich wie `2000-2999`.
setting-no-kind = { $name } in { $key } ist keine Art von Entität: `class`, `object_property`, `data_property`, `annotation_property`, `individual` oder `datatype`.
setting-language-missing = Ein Sprachkürzel angeben, etwa `en` oder `de-CH`.
setting-property-missing = Die IRI einer Annotationseigenschaft angeben.
setting-no-property = { $property } ist keine IRI einer Annotationseigenschaft.
setting-entry-nameless = Ein Eintrag von { $key } hat keinen Namen.
setting-entry-twice = { $name } steht doppelt in { $key }.
setting-entry-empty = { $name } in { $key } hat keinen Wert.
setting-no-rule = Noesis hat keine Regel { $rule }.
setting-no-group = Noesis hat keine Regelgruppe { $group }.
settings-without-project = Diese Optionen gehören zu einem Projekt; es ist keines offen.
settings-of-single-file = Diese Optionen gehören zu einem Projektordner; ein als einzelne Datei geöffnetes Projekt hat keinen.
form-bool = true oder false
form-int = eine ganze Zahl von { $min } bis { $max }{ $unit ->
    [Millis] {" "}(Millisekunden)
   *[None] {""}
    }
form-choice = eines von { $names } oder { $last }
form-text = ein Text
form-texts = eine Liste von Texten
form-text-list = eine Liste von Texten
form-table = eine Tabelle
form-tables = ein Array von Tabellen
form-rule = false, true oder ein Schweregrad ({ $names } oder { $last })

## Was die Einstellungen bewirken

option-project-name-title = Projektname
option-project-name = Der Name, den das Projekt zeigt. Ohne ihn der Name seines Ordners.
option-project-languages-title = Inhaltssprachen
option-project-languages = Die Sprachen des Projektinhalts in ihrer Reihenfolge, als Sprachkürzel (`en`, `de`). Ohne Angabe gelten die Sprachen des Systems.
option-project-exclude-title = Ausgeschlossene Dateien
option-project-exclude = Dateien im Projektordner, die nicht zum Projekt gehören. Importieren lassen sie sich trotzdem.
option-project-locked-title = Gesperrte Dateien
option-project-locked = Dokumente, die schreibgeschützt bleiben: eine Datei oder ein Ordner relativ zum Projektordner, oder ein Ordnername ohne `/`, der überall einen Ordner dieses Namens trifft.
option-rendering-names-title = Quellen der Namen
option-rendering-names = Woher der Name einer Entität kommt: Es zählt die erste Quelle, die einen liefert. Ohne Einträge zählen die Quellen der Voreinstellung; mit ihnen zeigt eine Annotationseigenschaft ohne Label auch ihr Präfix, z. B. `skos:definition`.
option-rendering-disambiguate-title = Entitäten mit gleichem Namen unterscheiden
option-rendering-disambiguate = Entitäten mit gleichem Namen zeigen den Namen aus der nächsten Quelle, die sie unterscheidet.
option-rendering-show-ambiguous-title = Gemeinsamen Namen in Klammern zeigen
option-rendering-show-ambiguous = Wo Entitäten unterschieden wurden, folgt ihr gemeinsamer Name in Klammern.
option-new-entities-separator-title = Wörter in der IRI
option-new-entities-separator = Wie sich die Wörter des Namens einer neuen Entität in ihrer IRI verbinden.
option-new-entities-separator-value-camel = Zusammen: CuttingTool
option-new-entities-separator-value-underscore = Mit Unterstrich: Cutting_Tool
option-new-entities-label-case-title = Label einer neuen Entität
option-new-entities-label-case = Wie das Label aus dem Namen entsteht.
option-new-entities-label-case-value-title = Groß: Cutting Tool
option-new-entities-label-case-value-lower = Klein: cutting tool
option-new-entities-label-case-value-as-typed = Wie eingegeben
option-new-entities-label-title = Label anlegen
option-new-entities-label = Der Name wird auch als `rdfs:label` angelegt.
option-new-entities-label-language-title = Sprache des Labels
option-new-entities-label-language = Ein Sprachkürzel wie `de`. Leer: die erste Inhaltssprache des Projekts.
option-new-entities-creator-title = Ersteller angeben
option-new-entities-creator = Neue Entitäten bekommen `dcterms:creator` mit deiner IRI.
option-new-entities-creator-iri-title = Deine IRI
option-new-entities-creator-iri = Eine IRI, die für dich steht, etwa deine ORCID: `https://orcid.org/…`.
option-new-entities-created-title = Erstellungsdatum angeben
option-new-entities-created = Neue Entitäten bekommen `dcterms:created` mit Datum und Uhrzeit in UTC.
option-new-entities-targets-title = Ontologie je Art
option-new-entities-targets = Wohin neue Entitäten einer Art kommen. Ohne Eintrag: in die Arbeitsontologie.
option-new-entities-iri-display-title = IRI im Dialog
option-new-entities-iri-display = Wie der Dialog für eine neue Entität deren IRI zeigt.
option-new-entities-iri-display-value-prefixed = Mit Präfix
option-new-entities-iri-display-value-full = Vollständig
option-new-entities-namespace-title = Namensraum
option-new-entities-namespace = Womit die IRIs neuer Entitäten beginnen: `ontology` (die IRI der Zielontologie), eine IRI oder ein Präfix mit `:`.
option-new-entities-namespaces-title = Namensräume einzelner Ontologien
option-new-entities-namespaces = Der Namensraum neuer Entitäten für einzelne Ontologien, je nach Ontologie-IRI, Dateiname oder Name ohne Endung; geschrieben wie der Namensraum oben.
option-new-entities-auto-id-title = Neue Entitäten nummerieren
option-new-entities-auto-id = Die IRI bekommt die nächste Nummer statt des Namens: die höchste vergebene plus eins.
option-new-entities-first-id-title = Erste ID
option-new-entities-first-id = Etwa `MFG_0000001`: der Text vor der Nummer, ihre Stellen und der Anfang der Zählung.
option-new-entities-first-ids-title = Erste IDs einzelner Ontologien
option-new-entities-first-ids = Die erste ID für einzelne Ontologien, je nach Ontologie-IRI, Dateiname oder Name ohne Endung.
option-new-entities-id-range-title = Meine Nummern
option-new-entities-id-range = Die Nummern, die du vergibst, etwa `2000-2999`, damit auf getrennten Branches niemand dieselbe nimmt. Die Bereiche im Team absprechen.
option-new-entities-name-case-title = Anfangsbuchstabe je Art
option-new-entities-name-case = Wie der Name in der IRI beginnt. Ohne Eintrag beginnen Klassen groß und alle anderen klein.
option-new-entities-name-case-value-upper = Groß
option-new-entities-name-case-value-lower = Klein
option-new-entities-name-case-value-as-typed = Wie eingegeben
option-new-entities-collision-title = Wenn es den Namen schon gibt
option-new-entities-collision = Was geschieht, wenn eine Entität derselben Art die IRI schon hat.
option-new-entities-collision-value-block = Nicht anlegen
option-new-entities-collision-value-number = Zahl anhängen: Tool2
option-diagnostics-user-rules-title = Persönliche Regeleinstellungen verwenden
option-diagnostics-user-rules = Regeln, Gruppen und das erlaubte leere Präfix gelten in diesem Projekt so, wie jeder sie für sich eingestellt hat, soweit das Projekt nicht selbst entscheidet; ausgeschaltet finden alle dieselben Probleme.
option-diagnostics-rules-title = Regeln
option-diagnostics-rules = Welche Regeln prüfen und wie schwer ihre Probleme wiegen.
option-diagnostics-groups-title = Regelgruppen
option-diagnostics-groups = Eine ausgeschaltete Gruppe prüft nichts.
option-diagnostics-allow-unused-empty-prefix-title = Unbenutztes leeres Präfix erlauben
option-diagnostics-allow-unused-empty-prefix = Das leere Präfix `:` ist kein Problem, wenn es nichts verwendet, unabhängig von seinem Namensraum.
option-diagnostics-exclude-title = Nicht geprüfte Ordner
option-diagnostics-exclude = Ordner, deren Dateien nicht geprüft werden, relativ zum Projektordner; ein Name ohne `/` trifft überall einen Ordner dieses Namens.
option-language-target-title = Sprachziele
option-language-target = Worin eine Ontologie und ihre Importhülle bleiben sollen: OWL-2-Profile (`EL`, `QL`, `RL`, `DL`) oder der Name einer Beschreibungslogik (`ALC`, `SROIQ(D)`), je Datei.
option-write-missing-declarations-title = Fehlende Deklarationen
option-write-missing-declarations = Was geschieht, wenn einem Dokument Deklarationen fehlen, die sein Format braucht, um das Geschriebene zu behalten.
option-write-missing-declarations-value-ask = Vor dem Ergänzen fragen
option-write-missing-declarations-value-add = Ohne Frage ergänzen
option-write-reads-differently-title = Axiome, die RDF anders liest
option-write-reads-differently = Was geschieht, wenn Turtle oder RDF/XML geänderte Axiome als andere zurückläse, z. B. eine Äquivalenz von drei Klassen als zwei von zwei Klassen.
option-write-reads-differently-value-reject = Änderung ablehnen
option-write-reads-differently-value-accept = So übernehmen, wie RDF sie liest
option-write-read-back-title = Dokumente vor dem Schreiben zurücklesen
option-write-read-back = Ein neu geschriebenes Dokument (umgewandelt oder ohne seinen Quelltext gespeichert) wird vor dem Schreiben zurückgelesen.
option-write-read-back-warning = Umgewandelte und neu geschriebene Dokumente werden nicht auf Verluste oder unlesbaren Text geprüft.
option-load-map-read-only-on-demand-title = Schreibgeschützte Importe erst bei Bedarf zuordnen
option-load-map-read-only-on-demand = Schreibgeschützte Importe werden ihrem Text erst zugeordnet, wenn eine Ansicht, ein Sprung oder ein Befehl sie braucht; bis dahin haben ihre Probleme keine Zeile, und Syntaxfehler fehlen. Ist das aus, wird nach dem Öffnen jedes Dokument im Hintergrund zugeordnet. Wirkt, wenn das Projekt das nächste Mal geöffnet oder neu geladen wird.
option-windows-unsaved-on-close-title = Ungespeicherter Text beim Schließen
option-windows-unsaved-on-close = Wer fragt, wenn ein Projektfenster mit seinen Editorfenstern schließt.
option-windows-unsaved-on-close-value-each-window = Jedes Fenster fragt
option-windows-unsaved-on-close-value-project-window = Das Projektfenster fragt einmal für alle
option-appearance-theme-title = Farbschema
option-appearance-theme = Das Farbschema aller Fenster.
option-appearance-theme-value-system = Wie das System
option-appearance-theme-value-dark = Islands Dunkel
option-appearance-theme-value-light = Islands Hell
option-appearance-animations-title = Animationen zeigen
option-appearance-animations = Tabs, Abschnitte und Fortschrittsbalken bewegen sich. Ist das aus, wechselt alles sofort. Verlangt das System reduzierte Bewegung, bewegt sich in keinem Fall etwas.
option-appearance-language-title = Sprache der Oberfläche
option-appearance-language = Der Inhalt von Ontologien wird nicht übersetzt; von mehreren Labels einer Entität zeigt sich eines in dieser Sprache vor einem in einer anderen Sprache des Systems. Spricht Noesis die Sprache des Systems nicht, ist die Oberfläche englisch.
option-appearance-language-value-system = Wie das System
option-appearance-language-value-en = English
option-appearance-language-value-de = Deutsch
option-editor-undo-depth-title = Schritte für Rückgängig
option-editor-undo-depth = Wie viele Schritte Rückgängig zurückreicht; 0 schaltet es aus. Bei weniger Schritten entfallen die ältesten sofort.
option-editor-undo-depth-unit = Schritte
option-editor-preview-on-select-title = Vorschau-Tab bei Auswahl öffnen
option-editor-preview-on-select = Eine Auswahl in einem Werkzeugfenster öffnet den Vorschau-Tab, wenn keiner offen ist. Ist das aus, öffnet er sich nur auf Wunsch.
option-editor-wide-tables-title = Breite Tabellen
option-editor-wide-tables = Wie sich Tabellen zeigen, die breiter als die Ansicht sind.
option-editor-wide-tables-value-scroll = Jede Tabelle scrollen
option-editor-wide-tables-value-wrap = Auf Breite der Ansicht umbrechen
option-editor-wide-tables-value-whole = Ganze Ansicht scrollen
option-editor-row-order-title = Reihenfolge der Zeilen
option-editor-row-order = In welcher Reihenfolge die Ansichten Zeilen zeigen. Das Verschieben einer Zeile ändert ihr Dokument, deshalb geht es nur in der Reihenfolge des Dokuments.
option-editor-row-order-value-custom = Eigene
option-editor-row-order-value-document = Wie im Dokument
option-editor-annotation-order-title = Annotationen zuerst
option-editor-annotation-order = Die Eigenschaften, deren Annotationen in der eigenen Reihenfolge zuerst stehen, in dieser Folge; die übrigen folgen nach Namen. Eine vollständige IRI oder ein Name wie `rdfs:label`.
option-editor-compact-empty-sections-title = Leere Abschnitte kompakt
option-editor-compact-empty-sections = Leere Abschnitte des Editors nehmen weniger Platz ein: fehlende Importe in einer Zeile, leere Gruppen ohne Aufklappen. Ist das aus, zeigen sie sich wie die anderen.
option-editor-mark-declared-title = Deklarierte Entitäten hervorheben
option-editor-mark-declared = Die Entitätsbäume zeigen Entitäten, die in der Arbeitsontologie deklariert sind, fett, und solche von außerhalb ihrer Importhülle kursiv.
option-tasks-idle-title = Hintergrundarbeit nach Eingaben pausieren
option-tasks-idle = Wie lange Prüfungen und Indizes nach einer Eingabe warten, bevor sie weiterlaufen.
option-cache-offline-title = Offline arbeiten
option-cache-offline = Kein Netzzugriff: Importe aus dem Web kommen nur aus dem Cache. Beim Wechsel zu online werden fehlende Importe aus dem Web geladen.
option-cache-max-age-days-title = Server erneut fragen nach
option-cache-max-age-days = Wie lange ein Import aus dem Web im Cache gilt, ohne den Server zu fragen. Mit 0 fragt jeder Start von Noesis: Das Projekt öffnet aus dem Cache, und was neuer ist, lädt danach.
option-cache-max-age-days-zero = bei jedem Start
option-cache-max-age-days-unit = Tagen
option-cache-timeout-title = Zeitlimit für Server
option-cache-timeout = Wie lange ein Server im Web für die Antwort brauchen darf, Umleitungen eingeschlossen, und wie lange er beim Senden des Inhalts pausieren darf. Das Herunterladen selbst darf länger dauern.
option-cache-folder-title = Cache-Ordner
option-cache-folder = Der Ordner des Caches für Importe aus dem Web, als absoluter Pfad. Ohne Angabe der Cache-Ordner des Benutzerkontos.
option-files-show-cache-folder-title = Cache-Ordner im Dateibaum zeigen
option-files-show-cache-folder = Liegt der Cache-Ordner im Projektordner, zeigt ihn das Werkzeugfenster „Projekt“ wie jeden anderen. Seine Dateien gehören in keinem Fall zum Projekt.
option-save-on-focus-loss-title = Speichern, wenn das Fenster den Fokus verliert
option-save-on-focus-loss = Geänderte Dokumente werden beim Wechsel in ein anderes Fenster gespeichert.
option-save-after-idle-title = Nach einer Pause speichern
option-save-after-idle = Geänderte Dokumente werden gespeichert, sobald sich eine Weile nichts geändert hat.
option-save-idle-seconds-title = Länge der Pause
option-save-idle-seconds = Wie lange sich nichts ändert, bevor geänderte Dokumente gespeichert werden.
option-save-idle-seconds-unit = Sekunden
option-popups-hover-open-title = Popups öffnen nach
option-popups-hover-open = Wie lange der Zeiger auf einem Verweis ruht, bevor sich dessen Popup öffnet.
option-popups-hover-close-title = Popups schließen nach
option-popups-hover-close = Wie lange ein Popup bleibt, nachdem der Zeiger es verlassen hat.
option-popups-tooltip-title = Tooltips zeigen nach
option-popups-tooltip = Wie lange der Zeiger auf einem Bedienelement ruht, bevor sich dessen Tooltip zeigt.
option-popups-problem-title-title = Titel eines Problems zeigen
option-popups-problem-title = Das Popup eines Problems sagt, was nicht stimmt.
option-popups-problem-explanation-title = Erklärung eines Problems zeigen
option-popups-problem-explanation = Das Popup eines Problems sagt, warum es eines ist. Ist das aus, steht das noch im Tooltip seines Titels.
option-popups-problem-fixes-title = Quickfixes eines Problems zeigen
option-popups-problem-fixes = Das Popup eines Problems bietet seine Quickfixes an. Ist das aus, zeigen sie sich, wenn du danach fragst.
option-notifications-info-duration-title = Benachrichtigungen ausblenden nach
option-notifications-info-duration = Wie lange eine Benachrichtigung bleibt, die nichts verlangt.
option-editor-external-drop-title = Dateien, die von außerhalb des Projekts abgelegt werden
option-editor-external-drop = Was mit einer Ontologie oder einem Katalog von außerhalb des Projekts geschieht, die auf dem Editor abgelegt werden.
option-editor-external-drop-value-ask = Fragen
option-editor-external-drop-value-copy-into-project = Ins Projekt kopieren
option-editor-external-drop-value-open-as-project = Als Projekt öffnen

## Die Seiten der Einstellungen

setting-unit-millis = ms
settings-group-editor = Editor
settings-group-ontologies = Ontologien
settings-group-tools = Werkzeuge
settings-page-appearance = Darstellung
settings-page-editor-general = Allgemein
settings-page-rendering = Anzeige von Namen
settings-page-new-entities = Neue Entitäten
settings-page-formatting = Formatierung
settings-page-imports = Importe und Kataloge
settings-page-inspections = Prüfungen
settings-page-cache = Online und Cache
settings-page-languages = Sprachen
settings-page-project = Projekt
settings-section-popups = Popups und Benachrichtigungen
settings-section-views = Tabs und Ansichten
settings-section-order = Reihenfolge
settings-section-saving = Speichern
settings-section-editing = Bearbeiten
settings-section-iris = IRIs
settings-section-numbers = Nummern
settings-section-annotations = Annotationen
settings-section-target = Ziel

## Gruppen einer Entität: Überschriften nach Manchester-Schlüsselwörtern bleiben, wie sie sind

slot-equivalent-to = Equivalent To
slot-subclass-of = SubClass Of
slot-general-class-axioms = Allgemeine Klassenaxiome
slot-disjoint-with = Disjoint With
slot-disjoint-union-of = Disjoint Union Of
slot-has-key = Has Key
slot-subproperty-of = SubProperty Of
slot-subproperty-chains = Eigenschaftsketten
slot-inverse-of = Inverse Of
slot-domains = Domains
slot-ranges = Ranges
slot-types = Types
slot-same-as = Gleiche Individuen
slot-different-from = Verschiedene Individuen
slot-object-property-assertions = Objekteigenschaftsaussagen
slot-data-property-assertions = Dateneigenschaftsaussagen
slot-negative-object-property-assertions = Negative Objekteigenschaftsaussagen
slot-negative-data-property-assertions = Negative Dateneigenschaftsaussagen
group-of-kind = { $group } ({ kind-title })
section-declarations = Deklarationen
section-annotations = Annotationen
section-characteristics = Merkmale
section-description = Beschreibung
section-usages = Verwendungen
name-from-property-tag = Aus { $property }@{ $tag }
name-from-property = Aus { $property }
name-from-fragment = Aus dem Fragment der IRI
name-from-default-prefix = Aus dem Kurznamen mit dem Standardpräfix
name-from-prefix = Aus dem Kurznamen mit dem Präfix { $prefix }:
name-from-iri = Aus der IRI
metric-axioms = Axiome
metric-logical-axioms = Logische Axiome
metric-classes = Klassen
metric-object-properties = Objekteigenschaften
metric-data-properties = Dateneigenschaften
metric-annotation-properties = Annotationseigenschaften
metric-individuals = Individuen
metric-datatypes = Datentypen
metric-imports-closure = Importhülle
unresolved-none = Kein Katalogeintrag, keine Projektdatei und keine Kopie im Cache
unresolved-catalog-target = Der Katalogeintrag in Zeile { $line } zeigt auf eine fehlende Datei: { $file }
unresolved-not-http = Weder eine Datei noch eine HTTP(S)-IRI
unresolved-offline = Offline und nicht im Cache
unresolved-http = Der Server antwortete mit { $status }
error-check-panicked = Die Prüfung ist abgestürzt: { $why }

## Warum ein Text eine Änderung nicht aufnimmt, nicht lädt oder nicht gelesen wird

in-line = Zeile { $line }: { $why }
place-block = der Block in Zeile { $line }
place-header = der Kopf der Ontologie
place-entry = ein Eintrag einer Anweisung
form-rejected = { $component }: { $why }
form-rdf = Horned-OWL kann die Komponente nicht als RDF schreiben: { $why }
form-no-source = das Dokument hat keinen Quelltext
form-no-source-in = { $format } hat keinen Quelltext
form-no-header = der Text hat keinen vollständigen Ontologiekopf
form-n-triples-prefix = N-Triples kennt keine Präfixe
form-rdf-xml-prefix = Änderungen an Präfixen werden in RDF/XML noch nicht geschrieben
form-no-rdf-element = das Dokument hat kein Element rdf:RDF mit Inhalt
form-character = das Zeichen { $character } lässt sich in XML nicht darstellen
form-element-name = <{ $iri }> hat keinen qualifizierten Namen für ein XML-Element
part-line = Zeile { $line }
part-move-with-input = eine Verschiebung zusammen mit einer Eingabe
part-other-group = die beiden Einträge gehören zu verschiedenen Gruppen
part-other-place = die beiden Einträge stehen an verschiedenen Stellen
part-no-entry = { $item } ist kein eigener Eintrag
part-not-in-header = { $item } steht nicht im Kopf der Ontologie
part-empty-entry = ein Eintrag ohne Inhalt
part-text-after-objects = ein Eintrag mit Text nach seinen Objekten
mismatch-rdf-xml-input = Eingaben im RDF/XML-Quelltext werden nicht unterstützt
mismatch-no-rejected-statement = ein abgelehnter Bereich ist keine Anweisung des Textes
mismatch-no-statement = keine Anweisung in Zeile { $line }
mismatch-not-rdf-xml = kein RDF/XML-Text
mismatch-missing = nicht im Text: { $component }
mismatch-unknown = der Text enthält eine Komponente, die das Modell nicht hat: { $component }
mismatch-still-there = nach dem Entfernen noch im Text: { $component }
edits-outside = die Änderung { $range } passt nicht zum Text
edits-out-of-order = die Änderung { $range } überlappt die vorige oder steht in falscher Reihenfolge
edits-not-composed = die Änderungen lassen sich nicht zusammensetzen
edit-in-character = die Grenze { $offset } der Änderung liegt innerhalb eines Zeichens
parser-grammar = die Grammatik für { $language } passt nicht zur tree-sitter-Bibliothek: { $why }
parser-no-tree = der Parser für { $language } lieferte keinen Baum
load-unknown-format = das Ontologieformat ist weder am Inhalt noch an der Dateiendung zu erkennen
load-parse = { $format }: { $why }
load-panic = der Leser für { $format } brach unerwartet ab: { $why }
xml-no-root = das Dokument hat kein Wurzelelement
xml-before-root = Inhalt vor dem Wurzelelement
xml-after-root = Inhalt nach dem Wurzelelement
xml-root-cut = das Wurzelelement ist abgeschnitten
xml-root-not-closed = das Wurzelelement ist nicht geschlossen
xml-not-closed = das Element ist nicht geschlossen
xml-end-tag = End-Tag ohne Start-Tag
xml-text-in-rdf = Text direkt in rdf:RDF
xml-declaration = Deklaration an falscher Stelle
xml-no-value = Attribut ohne Wert
xml-no-quotes = Attributwert ohne Anführungszeichen
xml-value-not-closed = Attributwert nicht geschlossen
xml-less-than = { $sign } in einem Attributwert
xml-duplicate-attribute = doppeltes Attribut
xml-language = ungültiges Sprachkürzel { $tag }
xml-undeclared-prefix = nicht deklariertes Präfix { $prefix }
xml-character = das Zeichen { $character } ist in XML nicht erlaubt
xml-ampersand = { $start } ohne { $end }
xml-character-reference = ungültige Zeichenreferenz { $reference }
xml-entity = nicht definierte Entität { $reference }
catalog-root = das Wurzelelement ist kein OASIS-Element { $expected }, sondern { $name } im Namensraum { $namespace }
catalog-no-attribute = { $element } ohne das Attribut { $attribute }
catalog-reference = { $reference } ist keine gültige IRI-Referenz
catalog-stale = der Katalogeintrag ist veraltet
name-at = { $problem } (Stelle { $at })
name-empty = leerer Name
name-start = ein Name beginnt mit AL oder S
name-parentheses = in Klammern darf nur (D) folgen
name-letter = kein Buchstabe eines Namens einer Beschreibungslogik
name-twice = ein Buchstabe kommt zweimal vor
trash-not-shown = der Papierkorb zeigt nicht, was er aufgenommen hat ({ $why })
trash-no-place = { $path } liegt im Papierkorb, der aber nicht sagte, wo
trash-several = { $path } kam inzwischen mehrmals in den Papierkorb
trash-missing = { $path } ist nach dem Löschen nicht im Papierkorb
trash-changed = der Papierkorb enthält an dieser Stelle etwas anderes, oder es wurde dort geändert
trash-from-elsewhere = es kam aus { $path }
unfit-change = die Änderung ergibt kein gültiges TOML: { $why }
unfit-table = { $key } muss eine Tabelle sein
unfit-tables = { $key } muss eine Liste von Tabellen sein
unfit-array = { $key } muss eine Liste sein
unfit-lost-entry = in { $key } fehlt inzwischen ein Eintrag

## Was die App sagt: der Start, ihre Fenster und das System

app-step-core = Kern wird gestartet …
app-step-interface = Oberfläche wird geladen …
app-layout-reset = Fensteranordnung zurückgesetzt
app-layout-not-saved = Fensteranordnung lässt sich nicht speichern
app-window-closing = Das Fenster schließt gerade oder verschiebt einen Tab
app-no-tabs = Keine Tabs zu verschieben
app-no-destination = Das Zielfenster ist nicht verfügbar
app-draft-differs = Das Zielfenster hat einen anderen ungespeicherten Entwurf dieser Datei
app-tab-not-taken = Das Zielfenster hat den Tab nicht übernommen
app-window-not-started = das Fenster ist nicht gestartet
app-no-web-link = kein Weblink: { $link }
app-cannot-open = { $what } lässt sich nicht öffnen: { $why }
app-path-not-absolute = kein absoluter Pfad: { $path }
app-no-path = kein Pfad: { $path }
app-path-gone = { $path } gibt es nicht
app-no-log = die App hat keinen Ordner für Protokolle
