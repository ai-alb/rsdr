//! Pictures going out, as files holding the very bytes that came in: dragged past the window
//! edge, or put on the clipboard. Nothing is encoded again.

use std::fs::FileTimes;
use std::os::windows::fs::FileTimesExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use clipboard_win::{options, raw, Clipboard};
use windows::Win32::Foundation::{LPARAM, POINT, RECT, WPARAM};
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx, IDataObject};
use windows::Win32::System::Ole::{IDropSource, DROPEFFECT};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{BHID_DataObject, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHParseDisplayName};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect, PostMessageW, WM_LBUTTONUP};
use windows_core::PCWSTR;

use crate::picture::origin::{self, Origin};
use crate::picture::Picture;

/// While running, files older than this are removed; a newer one may still be waiting to be pasted.
const KEEP: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Where the pictures going out are written.
fn temp() -> PathBuf {
    std::env::temp_dir().join("rsdraw-pictures")
}

/// Remove what was written there longer than `keep` ago, or everything with `None`.
/// Returns whether all of that is gone.
pub fn sweep(keep: Option<Duration>) -> bool {
    let mut all = true;
    for old in std::fs::read_dir(temp()).into_iter().flatten().flatten() {
        // a folder's own date is when it was last written to; the file in it has an older one
        let stale = keep.is_none_or(|k| old.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > k)));
        if stale {
            // one that is in use stays until next time; loose files are from earlier versions
            all &= std::fs::remove_dir_all(old.path()).or_else(|_| std::fs::remove_file(old.path())).is_ok();
        }
    }
    all
}

/// Write each picture to a temporary file with the name and dates of the one it came from,
/// each in a folder of its own, as two may be called the same.
fn files(pictures: &[Arc<Picture>]) -> Result<Vec<PathBuf>, String> {
    let folder = temp();
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    sweep(Some(KEEP));
    pictures
        .iter()
        .map(|p| {
            let own = folder.join(format!("{:x}", p.id));
            std::fs::create_dir_all(&own).map_err(|e| e.to_string())?;
            let kept = p.origin.as_ref().and_then(|o| origin::file_name(&o.name, p.kind()));
            let path = own.join(kept.unwrap_or_else(|| format!("rsdraw-{:x}.{}", p.id, p.kind().to_ascii_lowercase())));
            // made anew every time: that renews the folder's date, so it is not cleared as old.
            // If it is in use and stays, writing over it is tried
            let _ = std::fs::remove_file(&path);
            std::fs::write(&path, &p.bytes).map_err(|e| e.to_string())?;
            if let Some(o) = &p.origin {
                date(&path, o);
            }
            Ok(path)
        })
        .collect()
}

/// Give the file the dates of the original. A date that cannot be set is not worth failing for.
fn date(path: &Path, from: &Origin) {
    let mut times = FileTimes::new();
    if let Some(at) = origin::time(from.modified) {
        times = times.set_modified(at);
    }
    if let Some(at) = origin::time(from.created) {
        times = times.set_created(at);
    }
    if let Ok(file) = std::fs::File::options().write(true).open(path) {
        let _ = file.set_times(times);
    }
}

/// Put the pictures on the clipboard as copied files; with none, the clipboard is emptied.
/// Returns the clipboard's number afterwards, which tells whether it is still ours.
pub fn copy(pictures: &[Arc<Picture>]) -> Result<u32, String> {
    let paths: Vec<String> = files(pictures)?.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    {
        let owner = super::window().map_or(std::ptr::null_mut(), |w| w.0);
        let _open = Clipboard::new_attempts_for(owner.cast(), 10).map_err(|e| e.to_string())?;
        if paths.is_empty() {
            raw::empty().map_err(|e| e.to_string())?;
        } else {
            raw::set_file_list_with(&paths, options::DoClear).map_err(|e| e.to_string())?;
        }
    }
    Ok(number())
}

/// Changes each time anything is put on the clipboard.
pub fn number() -> u32 {
    raw::seq_num().map_or(0, std::num::NonZeroU32::get)
}

/// Whether the mouse is outside the window, frame included.
pub fn outside() -> bool {
    let Some(window) = super::window() else { return false };
    let (mut at, mut frame) = (POINT::default(), RECT::default());
    // SAFETY: both are given room for their answer
    let known = unsafe { GetCursorPos(&mut at).is_ok() && GetWindowRect(window, &mut frame).is_ok() };
    known && (at.x < frame.left || at.x >= frame.right || at.y < frame.top || at.y >= frame.bottom)
}

/// The shell's own data object for these files, the same as Explorer drags.
fn object(paths: &[PathBuf]) -> Result<IDataObject, String> {
    let mut held: Vec<*const ITEMIDLIST> = Vec::new();
    let made: windows_core::Result<IDataObject> = paths.iter().try_for_each(|path| parse(path).map(|item| held.push(item))).and_then(|()| {
        // SAFETY: every entry came from `SHParseDisplayName` and is still alive
        unsafe { SHCreateShellItemArrayFromIDLists(&held).and_then(|all| all.BindToHandler(None::<&IBindCtx>, &BHID_DataObject)) }
    });
    for item in held {
        // SAFETY: allocated by the shell, freed once
        unsafe { CoTaskMemFree(Some(item.cast())) };
    }
    made.map_err(|e| e.message())
}

fn parse(path: &Path) -> windows_core::Result<*const ITEMIDLIST> {
    let name: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
    let mut item = std::ptr::null_mut();
    // SAFETY: `name` ends in zero and outlives the call
    unsafe { SHParseDisplayName(PCWSTR(name.as_ptr()), None::<&IBindCtx>, &mut item, 0, None)? };
    Ok(item.cast_const())
}

/// Drag the pictures out as files, with the left button held. Returns when it is let go.
pub fn drag(pictures: &[Arc<Picture>]) -> Result<(), String> {
    let window = super::window().ok_or("dragging out could not be set up")?;
    let data = object(&files(pictures)?)?;
    super::OUT.store(true, Ordering::Relaxed);
    // SAFETY: called on the window's thread, where OLE was started; copy is the only effect
    let done = unsafe { SHDoDragDrop(Some(window), &data, None::<&IDropSource>, DROPEFFECT(1)) };
    super::OUT.store(false, Ordering::Relaxed);
    // the drag took the button's release: the window is told of it, or it stays "held"
    // SAFETY: a plain message to our own window
    let _ = unsafe { PostMessageW(Some(window), WM_LBUTTONUP, WPARAM(0), LPARAM(0)) };
    done.map(|_| ()).map_err(|e| e.message())
}
