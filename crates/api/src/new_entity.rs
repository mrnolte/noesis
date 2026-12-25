//! What the settings `[new_entities]` say, read.

use model::EntityKind;

/// The names of the kinds in tables of the settings.
const KINDS: [(&str, EntityKind); 6] = [
    ("class", EntityKind::Class),
    ("object_property", EntityKind::ObjectProperty),
    ("data_property", EntityKind::DataProperty),
    ("annotation_property", EntityKind::AnnotationProperty),
    ("individual", EntityKind::NamedIndividual),
    ("datatype", EntityKind::Datatype),
];

/// The kind the settings call `name`.
pub(crate) fn kind_named(name: &str) -> Option<EntityKind> {
    KINDS
        .iter()
        .find(|(own, _)| *own == name)
        .map(|(_, kind)| *kind)
}

/// The entry of the table `map` for `kind`.
pub(crate) fn for_kind(map: &[(String, String)], kind: EntityKind) -> Option<&str> {
    map.iter()
        .find(|(name, _)| kind_named(name) == Some(kind))
        .map(|(_, value)| value.as_str())
}
