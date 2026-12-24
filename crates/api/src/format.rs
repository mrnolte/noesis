//! Writing a document anew in Noesis' style, or in another format (`noesis format`).

use std::fs;

use camino::{Utf8Path, Utf8PathBuf};
use commands::save::{FileVersion, Replaces, SaveError};
use model::{Format, MissingDeclarations, ParsedOntology, ReadBack};

use crate::error::ApiError;
use crate::project::Project;
use crate::view::{Imports, declarations};

/// What to format how.
#[derive(Clone, Debug, Default)]
pub struct FormatRequest {
    /// The target format; `None` keeps the document's.
    pub to: Option<Format>,
    /// The file to write, whatever it holds; `None` writes the document's file, or with `to` the file with the
    /// target's extension, unless that is there already with another content ([`ApiError::OutputExists`]).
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

/// `write.read_back` in `settings`.
pub(crate) fn read_back_setting(settings: &settings::Settings) -> ReadBack {
    if settings.get(&settings::options::WRITE_READ_BACK) {
        ReadBack::Check
    } else {
        ReadBack::Skip
    }
}

impl Project {
    /// What `write.read_back` in the settings the project was opened with says for writing a whole document.
    pub fn read_back_setting(&self) -> ReadBack {
        read_back_setting(&self.state.settings())
    }

    /// What `write.missing_declarations` in the settings the project was opened with says for writing a whole
    /// document: add them, or ask, which a tool without questions takes as reject.
    pub fn missing_declarations(&self) -> MissingDeclarations {
        match self
            .state
            .settings()
            .get(&settings::options::WRITE_MISSING_DECLARATIONS)
        {
            settings::MissingDeclarations::Add => MissingDeclarations::Add,
            settings::MissingDeclarations::Ask => MissingDeclarations::Reject,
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
                encoding: state.encoding.to_string(),
            });
        }
        let target = request.to.unwrap_or(document.format());
        let not_writable = |reason| ApiError::NotWritable {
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
            err => not_writable(crate::refusal::write(&err)),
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
        // In place, also under another name for the same file (a link, another case), the file must still be the one
        // loaded and the document editable.
        let in_place = crate::paths::same_location(&output, &info.path);
        let replaces = if in_place {
            if !document.editable().is_editable() {
                return Err(ApiError::ReadOnly(info.path.clone()));
            }
            Replaces::OneOf(vec![FileVersion::Content(state.hash)])
        } else if request.output.is_some() {
            Replaces::Anything
        } else {
            Replaces::OneOf(vec![FileVersion::Missing])
        };
        commands::save::write_bytes(&output, &bytes, &replaces).map_err(|err| match err {
            SaveError::ExternallyChanged { path, .. } if !in_place => ApiError::OutputExists(path),
            err => err.into(),
        })?;
        Ok(FormatOutcome::Written(output))
    }
}
