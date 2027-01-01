//! What the links and images of a Markdown file lead to. The file may come from anyone: a reference is a mere text until
//! it is shown to name a file within the project folder, and only then is the file system asked. On Windows already
//! asking for `\\server\share` sends the user's credentials to that server.

use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{self, Read};

use camino::{Utf8Path, Utf8PathBuf};
use serde::Serialize;
use specta::Type;

use crate::ApiError;
use crate::message::msg;

/// Where a link of a Markdown file leads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type")]
pub enum FileLink {
    /// A heading of the file itself.
    Section {
        /// Its anchor; empty for the beginning of the file.
        anchor: String,
    },
    /// A file of the project.
    File {
        /// Its path relative to the project folder, with `/`, behind links within the project.
        path: String,
        /// The anchor of a heading in it.
        anchor: Option<String>,
    },
    /// A web link (`http`, `https`, `mailto`): the browser or mail program.
    Web {
        /// The link.
        href: String,
    },
}

/// The largest image shown, in bytes.
pub const IMAGE_LIMIT: u64 = 10 * 1024 * 1024;

/// How many links one path may go through.
const LINKS: usize = 40;

/// The longest reference a message names whole, in characters.
const NAMED: usize = 120;

/// Where the link `href` of the file `from` (absolute) leads.
pub(crate) fn link(root: &Utf8Path, from: &Utf8Path, href: &str) -> Result<FileLink, ApiError> {
    if crate::view::is_web_link(href) {
        return Ok(FileLink::Web {
            href: href.to_owned(),
        });
    }
    let (path, anchor) = href.split_once('#').unwrap_or((href, ""));
    let anchor = model::names::percent_decode(anchor).ok_or_else(|| no_path(href))?;
    if path.is_empty() {
        return Ok(FileLink::Section { anchor });
    }
    let (path, _) = locate(root, from, path)?;
    Ok(FileLink::File {
        path,
        anchor: Some(anchor).filter(|anchor| !anchor.is_empty()),
    })
}

/// The image `src` of the file `from` (absolute) as a `data:` address.
pub(crate) fn image(root: &Utf8Path, from: &Utf8Path, src: &str) -> Result<String, ApiError> {
    let (_, file) = locate(root, from, src)?;
    let io_error = |source| ApiError::Io {
        path: file.clone(),
        source,
    };
    let mut bytes = Vec::new();
    File::open(&file)
        .and_then(|opened| opened.take(IMAGE_LIMIT + 1).read_to_end(&mut bytes))
        .map_err(io_error)?;
    if bytes.len() as u64 > IMAGE_LIMIT {
        return Err(ApiError::Invalid(msg!(
            "error-image-too-large",
            file = file(file.clone())
        )));
    }
    let kind = kind(&file, &bytes)
        .ok_or_else(|| ApiError::Invalid(msg!("error-no-image", file = file(file.clone()))))?;
    Ok(format!("data:image/{kind};base64,{}", base64(&bytes)))
}

/// The image format of `bytes` by what they begin with; SVG, which is text, by the name of `file`.
fn kind(file: &Utf8Path, bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else if file
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
        && std::str::from_utf8(bytes).is_ok_and(|text| text.contains("<svg"))
    {
        Some("svg+xml")
    } else {
        None
    }
}

/// `bytes` in Base64, with padding.
fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let bits = (0..3).fold(0u32, |bits, i| {
            bits << 8 | u32::from(group.get(i).copied().unwrap_or(0))
        });
        for i in 0..4 {
            out.push(if i <= group.len() {
                char::from(DIGITS[(bits >> (18 - 6 * i) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

/// The part of a reference that fits in a message.
fn named(given: &str) -> String {
    let mut link: String = given.chars().take(NAMED).collect();
    if link.len() < given.len() {
        link.push('…');
    }
    link
}

/// A reference that is no path of a file in the project.
fn no_path(given: &str) -> ApiError {
    ApiError::Invalid(msg!("error-no-project-path", link = text(named(given))))
}

/// The file `given` of the project names, seen from the folder of the file `from`: its path relative to the project
/// folder, and where to read it. Both are its real place, no longer through links.
fn locate(
    root: &Utf8Path,
    from: &Utf8Path,
    given: &str,
) -> Result<(String, Utf8PathBuf), ApiError> {
    let outside = || ApiError::OutsideProject(given.to_owned());
    let path = given.split(['#', '?']).next().unwrap_or_default();
    let path = model::names::percent_decode(path).ok_or_else(|| no_path(given))?;
    // No drive, scheme or stream (`:`), no path from a root or of Windows (`\`).
    let foreign = |c: char| matches!(c, ':' | '\\') || c.is_control();
    if path.is_empty() || path.starts_with('/') || path.contains(foreign) {
        return Err(no_path(given));
    }
    if path.split('/').any(|name| !is_name(name)) {
        return Err(no_path(given));
    }
    let folder = from
        .parent()
        .and_then(|folder| folder.strip_prefix(root).ok())
        .ok_or_else(outside)?;
    let folder = folder.components().map(|part| part.to_string()).collect();
    let names = walked(folder, path.split('/')).ok_or_else(outside)?;

    // From here on the file system is asked, for one name after the other: a link on the way is looked at before it is
    // followed.
    let io_error = |source: io::Error| {
        let file = root.join(names.join("/"));
        if source.kind() == io::ErrorKind::NotFound {
            ApiError::NotFound(file)
        } else {
            ApiError::Io { path: file, source }
        }
    };
    let real_root = root.canonicalize_utf8().map_err(io_error)?;
    let mut left: VecDeque<String> = names.iter().cloned().collect();
    let mut at: Vec<String> = Vec::new();
    let mut links = 0;
    while let Some(name) = left.pop_front() {
        let path = root.join(at.join("/")).join(&name);
        if !fs::symlink_metadata(&path)
            .map_err(io_error)?
            .file_type()
            .is_symlink()
        {
            at.push(name);
            continue;
        }
        links += 1;
        let target = path.read_link_utf8().map_err(io_error)?;
        let target = linked(&[root, &real_root], &at, target.as_str())
            .filter(|_| links <= LINKS)
            .ok_or_else(outside)?;
        left = target.into_iter().chain(left).collect();
        at.clear();
    }
    // The file system has the last word, also on the letter case of the names.
    let real = root
        .join(at.join("/"))
        .canonicalize_utf8()
        .map_err(io_error)?;
    let relative = real.strip_prefix(&real_root).map_err(|_| outside())?;
    let metadata = fs::metadata(&real).map_err(io_error)?;
    if metadata.is_dir() {
        return Err(ApiError::Invalid(msg!(
            "error-link-to-folder",
            link = text(named(given))
        )));
    }
    if !metadata.is_file() {
        return Err(no_path(given));
    }
    let relative = relative.as_str().replace(std::path::MAIN_SEPARATOR, "/");
    let file = root.join(&relative);
    Ok((relative, file))
}

/// The names from the project folder to where `path` leads from the folder `from` in it; `None` above the project
/// folder.
fn walked<'a>(mut from: Vec<String>, path: impl Iterator<Item = &'a str>) -> Option<Vec<String>> {
    for name in path {
        match name {
            "" | "." => {}
            ".." => {
                from.pop()?;
            }
            name => from.push(name.to_owned()),
        }
    }
    Some(from)
}

/// The names from the project folder to the `target` of a link that lies in its folder `at`; `None` if it leads out.
/// `roots` are the spellings of the project folder. Decided by the text alone: `target` may be on a server.
fn linked(roots: &[&Utf8Path], at: &[String], target: &str) -> Option<Vec<String>> {
    // Without the prefix that Windows puts before a whole path.
    let spelt = |path: &str| {
        if !cfg!(windows) {
            return (path.to_owned(), false);
        }
        let path = path.replace('/', "\\");
        let plain = [r"\\?\", r"\??\"]
            .iter()
            .find_map(|prefix| path.strip_prefix(prefix));
        (plain.unwrap_or(&path).to_owned(), plain.is_some())
    };
    let separator = std::path::MAIN_SEPARATOR;
    let (target, whole) = spelt(target);
    let root = roots.iter().find_map(|root| {
        let (root, _) = spelt(root.as_str());
        let root = root.trim_end_matches(separator);
        let (start, rest) = target.split_at_checked(root.len())?;
        let same = start == root || cfg!(windows) && start.eq_ignore_ascii_case(root);
        (same && (rest.is_empty() || rest.starts_with(separator))).then(|| rest.to_owned())
    });
    let (from, path) = match root {
        Some(rest) => (Vec::new(), rest),
        None if whole || target.starts_with(['/', '\\']) => return None,
        None => (at.to_vec(), target),
    };
    let names = || path.split(separator);
    if names().any(|name| !is_name(name) || cfg!(windows) && name.contains(':')) {
        return None;
    }
    walked(from, names())
}

/// Whether `name` is the name of a file or folder on every system, or nothing, `.` or `..`. Windows drops dots and
/// spaces at the end of a name, and takes a name that begins like a device, `nul.png` too, for the device.
fn is_name(name: &str) -> bool {
    if matches!(name, "" | "." | "..") {
        return true;
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    let port = ["COM", "LPT"]
        .iter()
        .find_map(|port| stem.strip_prefix(port))
        .is_some_and(|number| {
            let mut number = number.chars();
            matches!(
                (number.next(), number.next()),
                (Some('0'..='9' | '¹' | '²' | '³'), None)
            )
        });
    let device = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    );
    !(port || device || name.contains('\\') || name.ends_with(['.', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project with `docs/notes.md` beside a folder `outside`, both with the file `secret.png`.
    struct Place {
        _dir: tempfile::TempDir,
        root: Utf8PathBuf,
        outside: Utf8PathBuf,
    }

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

    fn place() -> Place {
        let dir = tempfile::tempdir().unwrap();
        let base = Utf8Path::from_path(dir.path()).unwrap();
        let (root, outside) = (base.join("project"), base.join("outside"));
        for folder in [&root.join("docs/more"), &outside] {
            fs::create_dir_all(folder).unwrap();
        }
        for file in [
            root.join("top.png"),
            root.join("docs/a b.png"),
            root.join("docs/more/über.png"),
            outside.join("secret.png"),
        ] {
            fs::write(file, PNG).unwrap();
        }
        Place {
            _dir: dir,
            root,
            outside,
        }
    }

    impl Place {
        fn locate(&self, given: &str) -> Result<String, ApiError> {
            locate(&self.root, &self.root.join("docs/notes.md"), given).map(|(path, _)| path)
        }

        /// That `given` is refused for what it says, whatever the disk has.
        fn refuses(&self, given: &str) {
            let result = self.locate(given);
            assert!(
                matches!(
                    result,
                    Err(ApiError::Invalid(_) | ApiError::OutsideProject(_))
                ),
                "{given}: {result:?}"
            );
        }
    }

    /// Makes `link` a link to the folder `target`: a junction on Windows.
    #[cfg(any(windows, unix))]
    fn folder_link(target: &Utf8Path, link: &Utf8Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
        #[cfg(windows)]
        assert!(
            std::process::Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/J"])
                .args([link.as_str(), target.as_str()].map(|path| path.replace('/', "\\")))
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap()
                .success()
        );
    }

    #[test]
    fn a_reference_is_found_from_the_folder_of_its_file() {
        let place = place();
        for (given, path) in [
            ("../top.png", "top.png"),
            ("a%20b.png", "docs/a b.png"),
            ("./more//%C3%BCber.png?raw=true#part", "docs/more/über.png"),
            ("more/../../docs/a b.png", "docs/a b.png"),
        ] {
            let found = place.locate(given);
            assert_eq!(found.as_deref().ok(), Some(path), "{given}: {found:?}");
        }
        assert!(matches!(
            place.locate("gone.png"),
            Err(ApiError::NotFound(_))
        ));
        place.refuses("more");
        place.refuses("");
    }

    #[test]
    fn a_reference_that_climbs_out_of_the_project_is_refused() {
        let place = place();
        for given in [
            "../../outside/secret.png",
            "more/../../../outside/secret.png",
            "%2e%2e/%2E%2E/outside/secret.png",
            "..%2f..%2foutside%2fsecret.png",
            // Out and in again is out.
            "../../project/top.png",
        ] {
            place.refuses(given);
        }
    }

    #[test]
    fn an_absolute_reference_is_refused() {
        let place = place();
        let secret = place.outside.join("secret.png");
        let slashes = secret.as_str().replace('\\', "/");
        for given in [
            secret.to_string(),
            slashes.clone(),
            slashes.replace(':', "%3A"),
            slashes.replace('/', "%2F"),
            format!("file:///{slashes}"),
            format!("file:{slashes}"),
            format!("/{slashes}"),
            place.root.join("top.png").to_string(),
            "/top.png".to_owned(),
            "%2Ftop.png".to_owned(),
            r"\top.png".to_owned(),
            "C:top.png".to_owned(),
        ] {
            place.refuses(&given);
        }
    }

    #[test]
    fn a_reference_to_a_network_or_device_path_is_refused_as_text() {
        let place = place();
        for given in [
            r"\\server\share\a.png",
            "//server/share/a.png",
            "%5C%5Cserver%5Cshare%5Ca.png",
            "%2F%2Fserver/share/a.png",
            r"/\server\share\a.png",
            r"..\..\outside\secret.png",
            r"\\?\C:\a.png",
            r"\\?\UNC\server\share\a.png",
            r"\\.\pipe\a",
            r"\??\C:\a.png",
            "file://server/share/a.png",
        ] {
            place.refuses(given);
        }
    }

    #[test]
    fn a_reference_to_a_device_or_a_stream_is_refused_on_every_system() {
        let place = place();
        for given in [
            "CON",
            "nul",
            "aux.png",
            "more/Com1.tar.png",
            "LPT\u{b9}",
            "CONIN$",
            "prn .png",
            "NUL/../../top.png",
            "../top.png:stream",
            "../top.png%3Astream:$DATA",
            "../top.png.",
            "../top.png%20",
            ".. /.. /outside/secret.png",
            ".../secret.png",
            "a%00.png",
            "a%0A.png",
            "a%.png",
            "%c0%ae%c0%ae/top.png",
        ] {
            place.refuses(given);
        }
        // Names that only begin like a device.
        for given in ["console.png", "com10.png", "nullable"] {
            assert!(
                matches!(place.locate(given), Err(ApiError::NotFound(_))),
                "{given}"
            );
        }
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn a_link_on_disk_is_followed_only_within_the_project() {
        let place = place();
        folder_link(&place.outside, &place.root.join("docs/out"));
        folder_link(&place.root.join("docs/more"), &place.root.join("in"));
        folder_link(&place.root.join("docs/out"), &place.root.join("docs/twice"));
        for given in ["out/secret.png", "twice/secret.png", "out/gone.png"] {
            let result = place.locate(given);
            assert!(
                matches!(result, Err(ApiError::OutsideProject(_))),
                "{given}: {result:?}"
            );
        }
        // The file goes by its own place, so that no second text of it opens.
        let found = place.locate("../in/über.png");
        assert_eq!(found.as_deref().ok(), Some("docs/more/über.png"));
    }

    #[test]
    fn a_link_on_disk_to_a_network_path_leads_nowhere_before_it_is_followed() {
        let root = Utf8Path::new(if cfg!(windows) { r"C:\p" } else { "/p" });
        let to = |target: &str| linked(&[root], &["docs".to_owned()], target);
        for target in [
            r"\\server\share",
            "//server/share",
            r"\\?\UNC\server\share",
            r"\??\UNC\server\share",
            r"..\..\x",
            "../../x",
            "../nul",
        ] {
            assert_eq!(to(target), None, "{target}");
        }
        assert_eq!(to("../img/./a"), Some(vec!["img".into(), "a".into()]));
        assert_eq!(to(root.join("img").as_str()), Some(vec!["img".to_owned()]));
        assert_eq!(to(root.as_str()), Some(Vec::new()));
        #[cfg(windows)]
        {
            assert_eq!(to(r"\\?\c:\P\img"), Some(vec!["img".to_owned()]));
            for target in [r"C:\pictures", r"D:\p\img", r"C:img", r"\p\img", "/p/img"] {
                assert_eq!(to(target), None, "{target}");
            }
        }
    }

    #[test]
    fn base64_has_the_digits_of_the_standard() {
        // The examples of RFC 4648.
        for (bytes, digits) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes.as_bytes()), digits);
        }
        assert_eq!(base64(&[0xfb, 0xff]), "+/8=");
    }
}
