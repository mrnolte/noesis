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
problem-duplicate-ontology-iri = Eine andere Projektdatei hat dieselbe Ontologie-IRI { $iris }
problem-duplicate-version-iri = Eine andere Projektdatei hat dieselbe Versions-IRI { $iris }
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
problem-naming-convention = { $entities } { $count ->
    [one] ist
   *[other] sind
    } nicht wie die anderen in { $majority } benannt
problem-values-without-language = { $entity } hat { $count } Werte ohne Sprachangabe von { $property }
problem-values-in-language = { $entity } hat { $count } Werte @{ $language } von { $property }
problem-duplicate-annotation = Dieselbe Annotation von { $entity } steht in { $count } Ontologien
problem-missing-ontology-iri = Das Dokument hat keine Ontologie-IRI
problem-missing-disjointness = Die Ontologie hat keine Disjunktheitsaxiome
problem-iri-file-extension = Die Ontologie-IRI endet mit einer Dateiendung
problem-not-on-web = { $iri } liefert weder RDF noch HTML
problem-import-unresolved = Der Import { $import } lässt sich nicht auflösen
problem-no-local-copy = Der Import { $import } von { $importers } kommt nur aus dem Web
problem-catalog-repeated = { $iri } ist noch einmal derselben Datei zugeordnet wie in Zeile { $line }
problem-catalog-mapped-twice = { $iri } ist verschiedenen Zielen zugeordnet
problem-catalog-iri-mismatch = Der Katalog ordnet { $iri } der Datei { $file } zu, die { $declared } deklariert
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
problem-command-conflict = Der Befehl steht im Konflikt mit neueren Änderungen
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
detail-target-unusable = { $why }. Das Ziel in den Kennzahlen der Ontologie neu setzen oder den Eintrag aus .noesis/settings.toml entfernen.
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
fix-keep-value = „{ $value }“ behalten
fix-set-ontology-iri = Ontologie-IRI setzen …
fix-change-ontology-iri = Ontologie-IRI ändern …
fix-change-version-iri = Versions-IRI ändern …
fix-create-folder = Ordner anlegen
fix-remove-catalog-entry = Eintrag in { $file } entfernen (Zeile { $line })
fix-correct-catalog-mapping = Katalogzuordnung berichtigen
fix-map-to-local-file = Lokaler Datei zuordnen …
fix-create-local-copy = Lokale Kopie und Zuordnung anlegen
fix-resolve-imports-from = Importe aus { $file } auflösen
fix-exclude-named = { $file } aus dem Projekt ausschließen
fix-exclude = Datei aus dem Projekt ausschließen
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
rule-modeling-misused-annotation-description = Ein Label, das länger als der Kommentar, ihm gleich oder leer ist.
rule-modeling-misused-annotation-why = Label und Kommentar haben verschiedene Aufgaben, einen kurzen Namen und eine Erklärung; bei vertauschten, gleichen oder leeren Texten fehlt die Erklärung.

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
