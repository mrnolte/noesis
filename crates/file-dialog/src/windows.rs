//! Windows: the system's `IFileOpenDialog`, where folders may be chosen with a button „Select Folder“
//! (`IFileDialogCustomize`) that takes the selected folder, or else the folder the dialog shows. Runs on a thread of
//! its own with a single-threaded apartment, modal to the owner window.

use std::path::PathBuf;
use std::sync::Mutex;

use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::SystemServices::{SFGAO_FILESYSTEM, SFGAO_FOLDER};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FDE_OVERWRITE_RESPONSE, FDE_SHAREVIOLATION_RESPONSE, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM,
    FOS_PATHMUSTEXIST, FileOpenDialog, IFileDialog, IFileDialogControlEvents,
    IFileDialogControlEvents_Impl, IFileDialogCustomize, IFileDialogEvents, IFileDialogEvents_Impl,
    IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::core::{BOOL, ComObject, HRESULT, HSTRING, Interface, PCWSTR, Ref, implement};

use crate::{Error, Request};

/// The id of the button „Select Folder“.
const SELECT_FOLDER_ID: u32 = 1;

/// Shows the dialog modal to the window `owner` (its `HWND`, if any) and returns the chosen file or folder, or
/// `None` if the user cancelled. Blocks until the dialog closes: call it off the UI thread.
pub fn choose(owner: Option<isize>, request: &Request) -> Result<Option<PathBuf>, Error> {
    let request = request.clone();
    std::thread::Builder::new()
        .name("open-dialog".to_owned())
        .spawn(move || in_apartment(owner, &request))
        .map_err(|e| Error::Native(e.to_string()))?
        .join()
        .map_err(|_| Error::Native("the dialog thread panicked".to_owned()))?
}

fn in_apartment(owner: Option<isize>, request: &Request) -> Result<Option<PathBuf>, Error> {
    // SAFETY: initializes COM for this thread, which is ours alone; it is uninitialized below on the same thread,
    // after every COM object of the dialog is dropped.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
        .ok()
        .map_err(native)?;
    let result = show(owner, request);
    // SAFETY: pairs the successful `CoInitializeEx` above; `show` has dropped all its COM objects.
    unsafe { CoUninitialize() };
    result
}

fn native(err: windows::core::Error) -> Error {
    Error::Native(err.message())
}

/// The events of the dialog: only the button „Select Folder“ does something.
#[implement(IFileDialogEvents, IFileDialogControlEvents)]
struct Events {
    /// The folder taken with „Select Folder“.
    chosen: Mutex<Option<PathBuf>>,
}

impl IFileDialogEvents_Impl for Events_Impl {
    fn OnFileOk(&self, _: Ref<IFileDialog>) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnFolderChanging(
        &self,
        _: Ref<IFileDialog>,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnFolderChange(&self, _: Ref<IFileDialog>) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnSelectionChange(&self, _: Ref<IFileDialog>) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnShareViolation(
        &self,
        _: Ref<IFileDialog>,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<FDE_SHAREVIOLATION_RESPONSE> {
        Err(HRESULT(0x8000_4001_u32 as i32).into()) // E_NOTIMPL: the default response.
    }
    fn OnTypeChange(&self, _: Ref<IFileDialog>) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnOverwrite(
        &self,
        _: Ref<IFileDialog>,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<FDE_OVERWRITE_RESPONSE> {
        Err(HRESULT(0x8000_4001_u32 as i32).into())
    }
}

impl IFileDialogControlEvents_Impl for Events_Impl {
    fn OnItemSelected(
        &self,
        _: Ref<IFileDialogCustomize>,
        _: u32,
        _: u32,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnButtonClicked(
        &self,
        customize: Ref<IFileDialogCustomize>,
        id: u32,
    ) -> windows::core::Result<()> {
        if id != SELECT_FOLDER_ID {
            return Ok(());
        }
        let dialog: IFileDialog = customize.ok()?.cast()?;
        // A selected folder in the list wins over the folder the dialog shows, as in IntelliJ.
        // SAFETY: `dialog` is a live interface of the dialog that is showing on this thread.
        let selected = unsafe { dialog.GetCurrentSelection() }
            .ok()
            .filter(is_folder);
        // SAFETY: as above.
        let folder = match selected {
            Some(item) => item,
            None => unsafe { dialog.GetFolder() }?,
        };
        let path = path_of(&folder)?;
        if let Ok(mut chosen) = self.chosen.lock() {
            *chosen = Some(path);
        }
        // SAFETY: closes the dialog that is showing; `Show` returns with this result.
        unsafe { dialog.Close(ERROR_CANCELLED.to_hresult()) }
    }

    fn OnCheckButtonToggled(
        &self,
        _: Ref<IFileDialogCustomize>,
        _: u32,
        _: BOOL,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnControlActivating(
        &self,
        _: Ref<IFileDialogCustomize>,
        _: u32,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

fn is_folder(item: &IShellItem) -> bool {
    let mask = SFGAO_FOLDER | SFGAO_FILESYSTEM;
    // SAFETY: `item` is a live shell item; the call only reads its attributes.
    unsafe { item.GetAttributes(mask) }.is_ok_and(|attributes| attributes & mask == mask)
}

fn path_of(item: &IShellItem) -> windows::core::Result<PathBuf> {
    // SAFETY: `item` is a live shell item; the returned string is ours to read and to free with `CoTaskMemFree`.
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string();
        CoTaskMemFree(Some(name.0 as *const _));
        Ok(PathBuf::from(path.map_err(|e| {
            windows::core::Error::new(HRESULT(-1), e.to_string())
        })?))
    }
}

fn show(owner: Option<isize>, request: &Request) -> Result<Option<PathBuf>, Error> {
    // SAFETY: creates the system's open dialog in this thread's apartment, initialized in `in_apartment`.
    let dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }.map_err(native)?;
    let customize: IFileDialogCustomize = dialog.cast().map_err(native)?;
    let title = HSTRING::from(request.title.as_str());
    let names: Vec<HSTRING> = request
        .filters
        .iter()
        .map(|f| HSTRING::from(f.label()))
        .collect();
    let specs: Vec<HSTRING> = request
        .filters
        .iter()
        .map(|f| HSTRING::from(f.windows_spec()))
        .collect();
    let filters: Vec<COMDLG_FILTERSPEC> = names
        .iter()
        .zip(&specs)
        .map(|(name, spec)| COMDLG_FILTERSPEC {
            pszName: PCWSTR(name.as_ptr()),
            pszSpec: PCWSTR(spec.as_ptr()),
        })
        .collect();
    let events = ComObject::new(Events {
        chosen: Mutex::new(None),
    });
    let handler: IFileDialogEvents = events.to_interface();
    // SAFETY: every call goes to the live dialog created above, on its own thread. The strings behind `filters`
    // (`names`, `specs`) and `title` live until the end of this function, past `Show`.
    let cookie = unsafe {
        let options = dialog.GetOptions().map_err(native)?;
        dialog
            .SetOptions(options | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST)
            .map_err(native)?;
        dialog.SetTitle(&title).map_err(native)?;
        if !filters.is_empty() {
            dialog.SetFileTypes(&filters).map_err(native)?;
        }
        if let Some(folder) = &request.folder {
            let folder = HSTRING::from(folder.as_os_str());
            match SHCreateItemFromParsingName::<_, _, IShellItem>(&folder, None) {
                Ok(item) => dialog.SetFolder(&item).map_err(native)?,
                Err(err) => {
                    logging::debug!("the dialog starts in its own folder", code = err.code().0)
                }
            }
        }
        if request.folders {
            customize
                .AddPushButton(
                    SELECT_FOLDER_ID,
                    &HSTRING::from(request.buttons.select_folder.as_str()),
                )
                .map_err(native)?;
        }
        dialog.Advise(&handler).map_err(native)?
    };
    // SAFETY: shows the dialog modal to `owner`, a window handle the caller got from its own window; a stale
    // handle makes the dialog ownerless, not unsafe.
    let shown = unsafe { dialog.Show(owner.map(|hwnd| HWND(hwnd as *mut _))) };
    // SAFETY: the cookie came from `Advise` on the same dialog.
    if let Err(err) = unsafe { dialog.Unadvise(cookie) } {
        logging::debug!("cannot detach the dialog events", code = err.code().0);
    }
    let chosen = events.chosen.lock().ok().and_then(|mut c| c.take());
    if chosen.is_some() {
        return Ok(chosen);
    }
    match shown {
        // SAFETY: the dialog closed with a result, which `GetResult` hands out.
        Ok(()) => {
            let item = unsafe { dialog.GetResult() }.map_err(native)?;
            path_of(&item).map(Some).map_err(native)
        }
        Err(err) if err.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
        Err(err) => Err(native(err)),
    }
}
