//! The pages of the settings dialog and of the documentation of the settings: which options they show, in which order
//! and under which headings. Their words are `settings-group-…`, `settings-page-…` and `settings-section-…`.

use serde::Serialize;
use settings::options;
use specta::Type;

use crate::message::Message;

/// A page of the settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingsPageDto {
    /// Names the page, whatever the language.
    pub id: String,
    /// Its title.
    pub title: Message,
    /// The heading it stands under with the pages beside it.
    pub group: Option<Message>,
    /// Its sections.
    pub sections: Vec<SettingsSectionDto>,
}

/// A section of a page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct SettingsSectionDto {
    /// Its heading; `None` on a page of one section.
    pub title: Option<Message>,
    /// The keys of its options, in their order.
    pub options: Vec<String>,
}

struct Page {
    id: &'static str,
    group: Option<&'static str>,
    sections: &'static [Section],
}

struct Section {
    id: Option<&'static str>,
    options: &'static [&'static str],
}

/// The one section of a page.
const fn only(options: &'static [&'static str]) -> Section {
    Section { id: None, options }
}

const fn section(id: &'static str, options: &'static [&'static str]) -> Section {
    Section {
        id: Some(id),
        options,
    }
}

const PAGES: &[Page] = &[
    Page {
        id: "appearance",
        group: None,
        sections: &[only(&[
            options::APPEARANCE_THEME.key(),
            options::APPEARANCE_ANIMATIONS.key(),
        ])],
    },
    Page {
        id: "languages",
        group: None,
        sections: &[only(&[
            options::APPEARANCE_LANGUAGE.key(),
            options::PROJECT_LANGUAGES.key(),
        ])],
    },
    Page {
        id: "cache",
        group: None,
        sections: &[only(&[
            options::CACHE_OFFLINE.key(),
            options::CACHE_MAX_AGE_DAYS.key(),
            options::CACHE_TIMEOUT.key(),
            options::CACHE_FOLDER.key(),
            options::FILES_SHOW_CACHE_FOLDER.key(),
        ])],
    },
    Page {
        id: "project",
        group: None,
        sections: &[only(&[
            options::PROJECT_NAME.key(),
            options::PROJECT_EXCLUDE.key(),
            options::PROJECT_LOCKED.key(),
            options::LANGUAGE_TARGETS.key(),
        ])],
    },
    Page {
        id: "editor-general",
        group: Some("editor"),
        sections: &[
            section(
                "popups",
                &[
                    options::POPUPS_HOVER_OPEN.key(),
                    options::POPUPS_HOVER_CLOSE.key(),
                    options::POPUPS_TOOLTIP.key(),
                    options::POPUPS_PROBLEM_TITLE.key(),
                    options::POPUPS_PROBLEM_EXPLANATION.key(),
                    options::POPUPS_PROBLEM_FIXES.key(),
                    options::NOTIFICATIONS_INFO_DURATION.key(),
                ],
            ),
            section(
                "views",
                &[
                    options::EDITOR_PREVIEW_ON_SELECT.key(),
                    options::EDITOR_COMPACT_EMPTY_SECTIONS.key(),
                    options::EDITOR_MARK_DECLARED.key(),
                    options::EDITOR_WIDE_TABLES.key(),
                ],
            ),
            section(
                "order",
                &[
                    options::EDITOR_ROW_ORDER.key(),
                    options::EDITOR_ANNOTATION_ORDER.key(),
                ],
            ),
            section(
                "saving",
                &[
                    options::SAVE_ON_FOCUS_LOSS.key(),
                    options::SAVE_AFTER_IDLE.key(),
                    options::SAVE_IDLE_SECONDS.key(),
                    options::WINDOWS_UNSAVED_ON_CLOSE.key(),
                ],
            ),
            section(
                "editing",
                &[
                    options::EDITOR_UNDO_DEPTH.key(),
                    options::EDITOR_EXTERNAL_DROP.key(),
                    options::TASKS_IDLE.key(),
                ],
            ),
        ],
    },
    Page {
        id: "rendering",
        group: Some("ontologies"),
        sections: &[only(&[
            options::RENDERING_NAMES.key(),
            options::RENDERING_DISAMBIGUATE.key(),
            options::RENDERING_SHOW_AMBIGUOUS.key(),
        ])],
    },
    Page {
        id: "new-entities",
        group: Some("ontologies"),
        sections: &[
            section(
                "iris",
                &[
                    options::NEW_ENTITIES_NAMESPACE.key(),
                    options::NEW_ENTITIES_NAMESPACES.key(),
                    options::NEW_ENTITIES_SEPARATOR.key(),
                    options::NEW_ENTITIES_NAME_CASE.key(),
                    options::NEW_ENTITIES_COLLISION.key(),
                    options::NEW_ENTITIES_IRI_DISPLAY.key(),
                ],
            ),
            section(
                "numbers",
                &[
                    options::NEW_ENTITIES_AUTO_ID.key(),
                    options::NEW_ENTITIES_FIRST_ID.key(),
                    options::NEW_ENTITIES_FIRST_IDS.key(),
                    options::NEW_ENTITIES_ID_RANGE.key(),
                ],
            ),
            section(
                "annotations",
                &[
                    options::NEW_ENTITIES_LABEL.key(),
                    options::NEW_ENTITIES_LABEL_CASE.key(),
                    options::NEW_ENTITIES_LABEL_LANGUAGE.key(),
                    options::NEW_ENTITIES_CREATOR.key(),
                    options::NEW_ENTITIES_CREATOR_IRI.key(),
                    options::NEW_ENTITIES_CREATED.key(),
                ],
            ),
            section("target", &[options::NEW_ENTITIES_TARGETS.key()]),
        ],
    },
    Page {
        id: "formatting",
        group: Some("ontologies"),
        sections: &[only(&[
            options::WRITE_READ_BACK.key(),
            options::WRITE_READS_DIFFERENTLY.key(),
            options::WRITE_MISSING_DECLARATIONS.key(),
        ])],
    },
    Page {
        id: "imports",
        group: Some("ontologies"),
        sections: &[only(&[options::LOAD_MAP_READ_ONLY_ON_DEMAND.key()])],
    },
    // Besides these the page shows what the project suppresses.
    Page {
        id: "inspections",
        group: Some("tools"),
        sections: &[only(&[
            options::DIAGNOSTICS_USER_RULES.key(),
            options::DIAGNOSTICS_GROUPS.key(),
            options::DIAGNOSTICS_RULES.key(),
            options::DIAGNOSTICS_ALLOW_UNUSED_EMPTY_PREFIX.key(),
            options::DIAGNOSTICS_EXCLUDE.key(),
        ])],
    },
];

/// Every page, in the order they are listed; the pages of a group stand together.
pub fn settings_pages() -> Vec<SettingsPageDto> {
    let words = |of: &str, id: &str| Message::new(format!("settings-{of}-{id}"), []);
    PAGES
        .iter()
        .map(|page| SettingsPageDto {
            id: page.id.to_owned(),
            title: words("page", page.id),
            group: page.group.map(|id| words("group", id)),
            sections: page
                .sections
                .iter()
                .map(|section| SettingsSectionDto {
                    title: section.id.map(|id| words("section", id)),
                    options: section
                        .options
                        .iter()
                        .map(|key| (*key).to_owned())
                        .collect(),
                })
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_option_is_on_one_page() {
        let mut placed: Vec<&str> = PAGES
            .iter()
            .flat_map(|page| page.sections)
            .flat_map(|section| section.options)
            .copied()
            .collect();
        placed.sort_unstable();
        let mut every: Vec<&str> = settings::SCHEMA.iter().map(|spec| spec.key).collect();
        every.sort_unstable();
        assert_eq!(placed, every);
    }

    #[test]
    fn the_pages_of_a_group_stand_together() {
        let mut ids = BTreeSet::new();
        let mut groups = Vec::new();
        for page in PAGES {
            assert!(ids.insert(page.id), "{} twice", page.id);
            // One heading is enough for one section, and none for several leaves them unnamed.
            let named = page.sections.iter().all(|section| section.id.is_some());
            assert_eq!(named, page.sections.len() > 1, "{}", page.id);
            if groups.last() != Some(&page.group) {
                groups.push(page.group);
            }
        }
        let distinct: BTreeSet<_> = groups.iter().collect();
        assert_eq!(distinct.len(), groups.len(), "{groups:?}");
    }
}
