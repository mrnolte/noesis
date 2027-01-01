---
title: "Settings"
description: "Every option of Noesis: what it does, its values, its default and where it can be set."
tableOfContents:
  maxHeadingLevel: 2
---

<!-- Generated from the app by `just site-pages`; do not edit. -->

Every option of Noesis, in the order of the settings dialog (**File › Settings…**).

## Files

The dialog writes these files, and you can edit them as text. The later ones in the list win over the earlier ones.

- For you: `settings.toml` in the folder `%APPDATA%\noesis` on Windows, `$XDG_CONFIG_HOME/noesis` or else `~/.config/noesis` on Linux and `~/Library/Application Support/noesis` on macOS
- For the project: `.noesis/settings.toml` in the project folder, shared with everyone who works on it
- For the project on this computer: `.noesis/settings.local.toml` in the project folder, kept out of version control

The part of a key before the last dot is the table, the rest the name in it. `write.read_back` is written like this:

```toml
[write]
read_back = false
```

## Appearance

<h3 id="appearance-theme">Color Theme</h3>

The color theme of every window.

- Key: `appearance.theme`
- Value: one of these
  - `"system"` – Sync with System
  - `"dark"` – Islands Dark
  - `"light"` – Islands Light
- Default: `"system"`
- Can be set: for you

<h3 id="appearance-animations">Show Animations</h3>

Tabs, sections and progress bars move. Off, everything changes at once. If the system asks for reduced motion, nothing moves either way.

- Key: `appearance.animations`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for you

## Languages

<h3 id="appearance-language">Language of the Interface</h3>

The content of ontologies is not translated; of several labels of an entity, one in this language shows before one in another language of the system. Where Noesis does not speak the language of the system, it speaks English.

- Key: `appearance.language`
- Value: one of these
  - `"system"` – Sync with System
  - `"en"` – English
  - `"de"` – Deutsch
- Default: `"system"`
- Can be set: for you

<h3 id="project-languages">Content Languages</h3>

The languages of the project's content, in their order, as language tags (`en`, `de`). Without any, the languages of the system count.

- Key: `project.languages`
- Value: a list of language tags
- Default: empty
- Can be set: for the project

```toml
[project]
languages = ["en", "de"]
```

## Online \& Cache

<h3 id="cache-offline">Work Offline</h3>

No network access: web imports come from the cache only. Going online loads the web imports that are missing.

- Key: `cache.offline`
- Value: `true` (on) or `false` (off)
- Default: `false`
- Can be set: for you

<h3 id="cache-max-age-days">Ask Servers Again After</h3>

How long a cached web import is used without asking its server. With 0, every start of Noesis asks: the project opens from the cache, and what is newer loads afterwards.

- Key: `cache.max_age_days`
- Value: a whole number from 0 to 3650 days
- Default: `7` days
- Can be set: for you

<h3 id="cache-timeout">Time Limit for Servers</h3>

How long a server of the web may take to answer, redirects included, and how long it may pause while it sends the content. The download itself may take longer.

- Key: `cache.timeout`
- Value: a whole number from 1000 to 600000 ms
- Default: `10000` ms
- Can be set: for you

<h3 id="cache-folder">Cache Folder</h3>

The folder of the cache of web imports, as an absolute path. Empty, it is the cache folder of the user.

- Key: `cache.folder`
- Value: a text
- Default: empty
- Can be set: for you

<h3 id="files-show-cache-folder">Show the Cache Folder in the File Tree</h3>

Where the cache folder lies in the project folder, the Project tool window lists it like any other. Its files do not belong to the project either way.

- Key: `files.show_cache_folder`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for you

## Project

<h3 id="project-name">Project Name</h3>

The name the project shows. Without one, the name of its folder shows.

- Key: `project.name`
- Value: a text
- Default: empty
- Can be set: for the project

<h3 id="project-exclude">Excluded Files</h3>

Files in the project folder that do not belong to the project. They can still be imported.

- Key: `project.exclude`
- Value: a list of files or folders
- Default: empty
- Can be set: for the project

```toml
[project]
exclude = ["drafts"]
```

<h3 id="project-locked">Locked Files</h3>

Documents that stay read-only: a file or folder relative to the project folder, or a folder name without `/`, which matches a folder of that name anywhere.

- Key: `project.locked`
- Value: a list of files or folders
- Default: empty
- Can be set: for the project, for the project on this computer

```toml
[project]
locked = ["drafts"]
```

<h3 id="language-target">Language Targets</h3>

What an ontology and its imports closure should stay within: OWL 2 profiles (`EL`, `QL`, `RL`, `DL`) or a description logic name (`ALC`, `SROIQ(D)`), per file.

- Key: `language.target`
- Value: a table for each file, with targets for the ontology, for its imports closure or for both
- Default: no entries
- Can be set: for the project

```toml
[[language.target]]
file = "pizza.ttl"
ontology = "EL"
closure = "DL"
```

## Editor › General

### Popups and Notifications

<h4 id="popups-hover-open">Open Popups After</h4>

How long the pointer rests on a reference before its popup opens.

- Key: `popups.hover_open`
- Value: a whole number from 0 to 5000 ms
- Default: `380` ms
- Can be set: for you

<h4 id="popups-hover-close">Close Popups After</h4>

How long a popup stays after the pointer left it.

- Key: `popups.hover_close`
- Value: a whole number from 0 to 5000 ms
- Default: `220` ms
- Can be set: for you

<h4 id="popups-tooltip">Show Tooltips After</h4>

How long the pointer rests on a control before its tooltip shows.

- Key: `popups.tooltip`
- Value: a whole number from 0 to 5000 ms
- Default: `550` ms
- Can be set: for you

<h4 id="popups-problem-title">Show the Title of a Problem</h4>

The popup of a problem says what is wrong.

- Key: `popups.problem_title`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for you

<h4 id="popups-problem-explanation">Show the Explanation of a Problem</h4>

The popup of a problem says why it is one. Off, the tooltip of its title still does.

- Key: `popups.problem_explanation`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for you

<h4 id="popups-problem-fixes">Show the Quick Fixes of a Problem</h4>

The popup of a problem offers its quick fixes. Off, they show when you ask for them.

- Key: `popups.problem_fixes`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for you

<h4 id="notifications-info-duration">Hide Notifications After</h4>

How long a notification that asks for nothing stays.

- Key: `notifications.info_duration`
- Value: a whole number from 1000 to 60000 ms
- Default: `10000` ms
- Can be set: for you

### Tabs and Views

<h4 id="editor-preview-on-select">Open the Preview Tab on Selection</h4>

A selection in a tool window opens the preview tab when none is open. Off, it opens only on request.

- Key: `editor.preview_on_select`
- Value: `true` (on) or `false` (off)
- Default: `false`
- Can be set: for you

<h4 id="editor-compact-empty-sections">Compact Empty Sections</h4>

Empty sections of the editor take less room: no imports in one line, empty groups without folding. Off, they show like the others.

- Key: `editor.compact_empty_sections`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for you

<h4 id="editor-mark-declared">Mark Declared Entities</h4>

The entity trees show entities declared in the working ontology in bold, those declared outside its imports closure in italics.

- Key: `editor.mark_declared`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for you

<h4 id="editor-wide-tables">Wide Tables</h4>

How tables wider than the view show.

- Key: `editor.wide_tables`
- Value: one of these
  - `"scroll"` – Scroll Each Table
  - `"wrap"` – Wrap to View Width
  - `"whole"` – Scroll Whole View
- Default: `"scroll"`
- Can be set: for you

### Order

<h4 id="editor-row-order">Order of Rows</h4>

The order in which the views show rows. A move of a row changes its document, so rows move only in the order of the document.

- Key: `editor.row_order`
- Value: one of these
  - `"custom"` – Custom
  - `"document"` – As in the Document
- Default: `"custom"`
- Can be set: for you

<h4 id="editor-annotation-order">Annotations First</h4>

The properties whose annotations come first in the custom order, in this order; the others follow by name. A full IRI, or a name like `rdfs:label`.

- Key: `editor.annotation_order`
- Value: a list of texts
- Default: `"rdfs:label"`, `"rdfs:comment"`, `"skos:definition"`, `"http://purl.obolibrary.org/obo/IAO_0000115"`
- Can be set: for you, for the project

### Saving

<h4 id="save-on-focus-loss">Save When the Window Loses the Focus</h4>

Changed documents are saved when you switch to another window.

- Key: `save.on_focus_loss`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for you

<h4 id="save-after-idle">Save After a Pause</h4>

Changed documents are saved once nothing changed for a while.

- Key: `save.after_idle`
- Value: `true` (on) or `false` (off)
- Default: `false`
- Can be set: for you

<h4 id="save-idle-seconds">Length of the Pause</h4>

How long nothing changes before changed documents are saved.

- Key: `save.idle_seconds`
- Value: a whole number from 1 to 3600 seconds
- Default: `15` seconds
- Can be set: for you
- Only counts while [Save After a Pause](#save-after-idle) is on

<h4 id="windows-unsaved-on-close">Unsaved Text on Closing</h4>

Who asks when a project window closes with its editor windows.

- Key: `windows.unsaved_on_close`
- Value: one of these
  - `"each_window"` – Every Window Asks
  - `"project_window"` – The Project Window Asks Once for All
- Default: `"each_window"`
- Can be set: for you

### Editing

<h4 id="editor-undo-depth">Undo Steps</h4>

How many steps undo reaches back; 0 turns undo off. Fewer steps drop the oldest at once.

- Key: `editor.undo_depth`
- Value: a whole number from 0 to 10000 steps
- Default: `500` steps
- Can be set: for you

<h4 id="editor-external-drop">Files Dropped from Outside the Project</h4>

What an ontology or catalog from outside the project does when dropped on the editor.

- Key: `editor.external_drop`
- Value: one of these
  - `"ask"` – Ask
  - `"copy_into_project"` – Copy into Project
  - `"open_as_project"` – Open as Project
- Default: `"ask"`
- Can be set: for you

<h4 id="tasks-idle">Pause Background Work After Input</h4>

How long checks and indexes wait after input before they go on.

- Key: `tasks.idle`
- Value: a whole number from 0 to 10000 ms
- Default: `500` ms
- Can be set: for you

## Ontologies › Rendering

<h3 id="rendering-names">Sources of Names</h3>

Where the name of an entity comes from: the first source that gives one counts. Without entries, the default sources count; with them, an annotation property without a label shows its prefix too, e.g. `skos:definition`.

- Key: `rendering.names`
- Value: a list of `rdfs:label`, `skos:prefLabel` or the IRI of another annotation property, each for texts without a language, or with `@` for some: `@en` for a language, `@project` for the content languages, `@interface` for the language of the interface, `@system` for the languages of the system, `@*` for all; or `fragment` for the end of the IRI, `prefixed` for the prefixed name, `iri` for the whole IRI
- Default: `"rdfs:label@project"`, `"rdfs:label"`, `"rdfs:label@interface"`, `"rdfs:label@system"`, `"rdfs:label@en"`, `"skos:prefLabel@project"`, `"skos:prefLabel"`, `"skos:prefLabel@interface"`, `"skos:prefLabel@system"`, `"skos:prefLabel@en"`, `"fragment"`, `"prefixed"`
- Can be set: for you, for the project

```toml
[rendering]
names = ["rdfs:label@en", "rdfs:label", "fragment"]
```

<h3 id="rendering-disambiguate">Tell Entities with the Same Name Apart</h3>

Entities with the same name show the name from the next source that tells them apart.

- Key: `rendering.disambiguate`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for you, for the project

<h3 id="rendering-show-ambiguous">Show the Shared Name in Parentheses</h3>

Where entities were told apart, the name they share follows in parentheses.

- Key: `rendering.show_ambiguous`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for you, for the project
- Only counts while [Tell Entities with the Same Name Apart](#rendering-disambiguate) is on

## Ontologies › New Entities

### IRIs

<h4 id="new-entities-namespace">Namespace</h4>

Where the IRIs of new entities begin: `ontology` (the IRI of the target ontology), an IRI, or a prefix with `:`.

- Key: `new_entities.namespace`
- Value: a text
- Default: `"ontology"`
- Can be set: for the project

<h4 id="new-entities-namespaces">Namespaces of Single Ontologies</h4>

The namespace of new entities for single ontologies, each by ontology IRI, file name, or name without extension; written as the namespace above.

- Key: `new_entities.namespaces`
- Value: a table with a namespace for each ontology
- Default: no entries
- Can be set: for the project

```toml
[new_entities.namespaces]
"pizza.ttl" = "https://example.org/pizza#"
```

<h4 id="new-entities-separator">Words in the IRI</h4>

How the words of the name of a new entity join in its IRI.

- Key: `new_entities.separator`
- Value: one of these
  - `"camel"` – Joined: CuttingTool
  - `"underscore"` – With Underscore: Cutting\_Tool
- Default: `"camel"`
- Can be set: for the project

<h4 id="new-entities-name-case">First Letter by Kind</h4>

How the name in the IRI begins. Without an entry, classes begin with a capital and all others with a small letter.

- Key: `new_entities.name_case`
- Value: a table with one of these for each of `class`, `object_property`, `data_property`, `annotation_property`, `individual`, `datatype`
  - `"upper"` – Uppercase
  - `"lower"` – Lowercase
  - `"as_typed"` – As Typed
- Default: no entries
- Can be set: for the project

```toml
[new_entities.name_case]
individual = "upper"
```

<h4 id="new-entities-collision">If the Name Is Taken</h4>

What happens when an entity of the same kind has the IRI already.

- Key: `new_entities.collision`
- Value: one of these
  - `"block"` – Do Not Create
  - `"number"` – Add a Number: Tool2
- Default: `"block"`
- Can be set: for the project

<h4 id="new-entities-iri-display">IRI in the Dialog</h4>

How the dialog for a new entity shows its IRI.

- Key: `new_entities.iri_display`
- Value: one of these
  - `"prefixed"` – With Prefix
  - `"full"` – In Full
- Default: `"prefixed"`
- Can be set: for the project

### Numbers

<h4 id="new-entities-auto-id">Number New Entities</h4>

The IRI gets the next number instead of the name: the highest one in use plus one.

- Key: `new_entities.auto_id`
- Value: `true` (on) or `false` (off)
- Default: `false`
- Can be set: for the project

<h4 id="new-entities-first-id">First ID</h4>

Such as `MFG_0000001`: the text before the number, its digits, and where counting starts.

- Key: `new_entities.first_id`
- Value: a text
- Default: empty
- Can be set: for the project
- Only counts while [Number New Entities](#new-entities-auto-id) is on

<h4 id="new-entities-first-ids">First IDs of Single Ontologies</h4>

The first ID for single ontologies, each by ontology IRI, file name, or name without extension.

- Key: `new_entities.first_ids`
- Value: a table with a first ID for each ontology
- Default: no entries
- Can be set: for the project
- Only counts while [Number New Entities](#new-entities-auto-id) is on

```toml
[new_entities.first_ids]
"pizza.ttl" = "PIZZA_0000001"
```

<h4 id="new-entities-id-range">My Numbers</h4>

The numbers you give, such as `2000-2999`, so that people on separate branches never use the same one. Agree on the ranges in your team.

- Key: `new_entities.id_range`
- Value: a text
- Default: empty
- Can be set: for the project on this computer
- Only counts while [Number New Entities](#new-entities-auto-id) is on

### Annotations

<h4 id="new-entities-label">Add a Label</h4>

The name is also added as `rdfs:label`.

- Key: `new_entities.label`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for the project

<h4 id="new-entities-label-case">Label of a New Entity</h4>

How the label is made from the name.

- Key: `new_entities.label_case`
- Value: one of these
  - `"title"` – Capitalized: Cutting Tool
  - `"lower"` – Lowercase: cutting tool
  - `"as_typed"` – As Typed
- Default: `"title"`
- Can be set: for the project
- Only counts while [Add a Label](#new-entities-label) is on

<h4 id="new-entities-label-language">Language of the Label</h4>

A language tag such as `en`. Empty: the first content language of the project.

- Key: `new_entities.label_language`
- Value: a text
- Default: empty
- Can be set: for the project
- Only counts while [Add a Label](#new-entities-label) is on

<h4 id="new-entities-creator">Add the Creator</h4>

New entities get `dcterms:creator` with your IRI.

- Key: `new_entities.creator`
- Value: `true` (on) or `false` (off)
- Default: `false`
- Can be set: for you, for the project

<h4 id="new-entities-creator-iri">Your IRI</h4>

An IRI that stands for you, such as your ORCID: `https://orcid.org/…`.

- Key: `new_entities.creator_iri`
- Value: a text
- Default: empty
- Can be set: for you
- Only counts while [Add the Creator](#new-entities-creator) is on

<h4 id="new-entities-created">Add the Creation Date</h4>

New entities get `dcterms:created` with date and time in UTC.

- Key: `new_entities.created`
- Value: `true` (on) or `false` (off)
- Default: `false`
- Can be set: for you, for the project

### Target

<h4 id="new-entities-targets">Ontology by Kind</h4>

Where new entities of a kind go. Without an entry: the working ontology.

- Key: `new_entities.targets`
- Value: a table with an ontology for each of `class`, `object_property`, `data_property`, `annotation_property`, `individual`, `datatype`
- Default: no entries
- Can be set: for the project

```toml
[new_entities.targets]
individual = "pizza.ttl"
```

## Ontologies › Formatting

<h3 id="write-read-back">Read Documents Back Before Writing</h3>

A document written anew (converted, or saved without its source text) is read back before it is written.

- Key: `write.read_back`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for you, for the project

**With `false`:** Converted and newly written documents are not checked for losses or for text that does not read.

<h3 id="write-reads-differently">Axioms That RDF Reads Differently</h3>

What happens when Turtle or RDF/XML would read changed axioms back as other axioms, e.g. an equivalence of three classes as two of two classes.

- Key: `write.reads_differently`
- Value: one of these
  - `"reject"` – Refuse the Change
  - `"accept"` – Take Them as RDF Reads Them
- Default: `"reject"`
- Can be set: for you, for the project

<h3 id="write-missing-declarations">Missing Declarations</h3>

What happens when a document lacks declarations its format needs to keep what is written.

- Key: `write.missing_declarations`
- Value: one of these
  - `"ask"` – Ask Before Adding
  - `"add"` – Add Without Asking
- Default: `"ask"`
- Can be set: for you, for the project

## Ontologies › Imports \& Catalogs

<h3 id="load-map-read-only-on-demand">Map Read-Only Imports on Demand</h3>

Read-only imports are mapped to their text only once a view, a jump or a command needs them; until then their problems have no line and syntax errors are missing. Off, every document is mapped in the background after opening. Takes effect when the project is next opened or reloaded.

- Key: `load.map_read_only_on_demand`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for you, for the project

## Tools › Inspections

<h3 id="diagnostics-user-rules">Use Personal Rule Settings</h3>

Rules, groups and the allowed empty prefix as each user set them count in this project unless it decides itself; turned off, everyone finds the same problems.

- Key: `diagnostics.user_rules`
- Value: `true` (on) or `false` (off)
- Default: `true`
- Can be set: for the project

<h3 id="diagnostics-groups">Groups of Rules</h3>

A group turned off checks nothing.

- Key: `diagnostics.groups`
- Value: a table with `false` or `true` for each of `syntax`, `imports`, `prefixes`, `literals`, `entities`, `metadata`, `catalog`, `project`, `modeling`, `language`
- Default: no entries: every rule is on with its own severity
- Can be set: for you, for the project, for the project on this computer

```toml
[diagnostics.groups]
modeling = false
```

<h3 id="diagnostics-rules">Rules</h3>

Which rules check, and how serious their problems are.

- Key: `diagnostics.rules`
- Value: a table with `false`, `true` or a severity (`"Error"`, `"Warning"`, `"WeakWarning"`, `"Info"`) for each [rule](../../problems/)
- Default: no entries: every rule is on with its own severity
- Can be set: for you, for the project, for the project on this computer

```toml
[diagnostics.rules]
"import.unused" = "Info"
```

<h3 id="diagnostics-allow-unused-empty-prefix">Allow an Unused Empty Prefix</h3>

The empty prefix `:` is no problem when nothing uses it, whatever its namespace.

- Key: `diagnostics.allow_unused_empty_prefix`
- Value: `true` (on) or `false` (off)
- Default: `false`
- Can be set: for you, for the project

<h3 id="diagnostics-exclude">Unchecked Folders</h3>

Folders whose files are not checked, relative to the project folder; a name without `/` matches a folder of that name anywhere.

- Key: `diagnostics.exclude`
- Value: a list of files or folders
- Default: empty
- Can be set: for the project, for the project on this computer

```toml
[diagnostics]
exclude = ["drafts"]
```
