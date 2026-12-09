//! Writing a document anew in Noesis' style, or in another format (`noesis format`).

use std::fs;

use camino::{Utf8Path, Utf8PathBuf};
use model::{Format, MissingDeclarations, ParsedOntology, ReadBack};

use crate::error::ApiError;
use crate::project::{Project, ProjectState};
use crate::view::{Imports, declarations};

/// What to format how.
#[derive(Clone, Debug, Default)]
pub struct FormatRequest {
    /// The target format; `None` keeps the document's.
    pub to: Option<Format>,
    /// The file to write; `None` writes the document's file, or with `to` the file with the target's extension.
    pub output: Option<Utf8PathBuf>,
    /// Only tell whether the file would change; write nothing.
    pub check: bool,
    /// Whether to add declarations the target format needs that the document and its imports lack.
    pub missing_declarations: MissingDeclarations,
    /// Whether the written text is read back before the file is written.
    pub read_back: ReadBack,
}

/// What formatting did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatOutcome {
    /// The file already holds the text.
    Unchanged(Utf8PathBuf),
    /// The file would change (with [`FormatRequest::check`]).
    WouldChange(Utf8PathBuf),
    /// The file was written.
    Written(Utf8PathBuf),
}

/// `write.missing_declarations` for the project of `state` and the user settings file `user`: the project's
/// settings (a project of a single file has none) before the user's; settings that do not read count as unset.
pub(crate) fn missing_declarations_setting(
    state: &ProjectState,
    user: Option<&Utf8Path>,
) -> settings::MissingDeclarationsSetting {
    let root = state.settings_root();
    settings::missing_declarations(user, root).unwrap_or_else(|err| {
        tracing::warn!(%err, "the settings do not read; missing declarations are asked for");
        settings::MissingDeclarationsSetting::default()
    })
}

/// `write.read_back` for the project of `state` and the user settings file `user`, as
/// [`missing_declarations_setting`] reads it; settings that do not read count as unset (read back).
pub(crate) fn read_back_setting(state: &ProjectState, user: Option<&Utf8Path>) -> ReadBack {
    let root = state.settings_root();
    match settings::read_back(user, root) {
        Ok(true) => ReadBack::Check,
        Ok(false) => ReadBack::Skip,
        Err(err) => {
            tracing::warn!(%err, "the settings do not read; written documents are read back");
            ReadBack::Check
        }
    }
}

impl Project {
    /// What `write.read_back` in the project and the user's settings says for writing a whole document.
    pub fn read_back_setting(&self) -> ReadBack {
        let user = settings::user_settings_file();
        read_back_setting(&self.state, user.as_deref())
    }

    /// What `write.missing_declarations` in the project and the user's settings says for writing a whole document:
    /// add them, or ask, which a tool without questions takes as reject.
    pub fn missing_declarations(&self) -> MissingDeclarations {
        let user = settings::user_settings_file();
        match missing_declarations_setting(&self.state, user.as_deref()) {
            settings::MissingDeclarationsSetting::Add => MissingDeclarations::Add,
            settings::MissingDeclarationsSetting::Ask => MissingDeclarations::Reject,
        }
    }

    /// Writes the document of `file` anew: Turtle, Manchester and RDF/XML through the syntax layer in Noesis'
    /// style, the other formats through Horned-OWL. Byte order mark and line ends of the file stay, the
    /// file is written atomically and only if it changes. Comments and the layout of the text are not kept.
    /// Declarations the target format needs are added only with [`FormatRequest::missing_declarations`].
    pub fn format(
        &self,
        file: &Utf8Path,
        request: &FormatRequest,
    ) -> Result<FormatOutcome, ApiError> {
        let info = self
            .document(file)
            .ok_or_else(|| ApiError::NotLoaded(file.to_owned()))?;
        let (snapshot, sources) = self.snapshots().latest_with_sources();
        let document = snapshot
            .document(info.id)
            .ok_or_else(|| ApiError::NotLoaded(file.to_owned()))?;
        if let Some(source) = sources.get(info.id)
            && let Some(broken) = source.broken().first()
        {
            return Err(ApiError::SyntaxError {
                path: info.path.clone(),
                line: broken.line(source.text()),
            });
        }
        let state = document.file();
        if !state.encoding.is_supported() {
            return Err(ApiError::UnsupportedEncoding {
                path: info.path.clone(),
                encoding: format!("{:?}", state.encoding),
            });
        }
        let target = request.to.unwrap_or(document.format());
        let not_writable = |reason: String| ApiError::NotWritable {
            path: info.path.clone(),
            format: target,
            reason,
        };
        let imports: Vec<ParsedOntology> = Imports::new(&self.state, &snapshot, &sources)
            .closure(info.id)
            .into_iter()
            .filter(|doc| *doc != info.id)
            .filter_map(|doc| snapshot.document(doc).map(|d| declarations(d)))
            .collect();
        let imports: Vec<&ParsedOntology> = imports.iter().collect();
        let bytes = syntax::write_whole(
            document,
            target,
            state.bom,
            state.line_end,
            &imports,
            request.missing_declarations,
            request.read_back,
        )
        .map_err(|err| match err {
            syntax::WriteError::MissingDeclarations { format, entities } => {
                ApiError::MissingDeclarations {
                    format,
                    iris: entities.iter().map(|(_, iri)| iri.to_string()).collect(),
                    token: None,
                }
            }
            err => not_writable(err.to_string()),
        })?
        .into_bytes();
        let output = match (&request.output, request.to) {
            (Some(output), _) => resolver::absolute(output).map_err(|source| ApiError::Io {
                path: output.clone(),
                source,
            })?,
            (None, Some(to))
                if Some(to) != info.path.extension().and_then(Format::from_extension) =>
            {
                info.path.with_extension(to.extension())
            }
            (None, _) => info.path.clone(),
        };
        if fs::read(&output).is_ok_and(|current| current == bytes) {
            return Ok(FormatOutcome::Unchanged(output));
        }
        if request.check {
            return Ok(FormatOutcome::WouldChange(output));
        }
        // In place, the file must still be the one loaded and the document editable.
        let expected = if output == info.path {
            if !document.editable().is_editable() {
                return Err(ApiError::ReadOnly(info.path.clone()));
            }
            Some(state.hash)
        } else {
            None
        };
        commands::save::write_bytes(&output, &bytes, expected)?;
        Ok(FormatOutcome::Written(output))
    }
}
