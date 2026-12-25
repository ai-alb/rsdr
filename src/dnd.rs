//! Drag and drop into the window: an OLE drop target in place of `winit`'s, which takes files
//! only and gives no position. The data is copied out while the drag is still alive.

use std::cell::Cell;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use eframe::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HGLOBAL, HWND, POINT, POINTL};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{IDataObject, IStream, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STREAM_SEEK_SET, TYMED_HGLOBAL, TYMED_ISTREAM};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{IDropTarget, IDropTarget_Impl, OleGetClipboard, OleInitialize, RegisterDragDrop, ReleaseStgMedium, CF_HDROP, CF_UNICODETEXT, DROPEFFECT};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows_core::{implement, Ref};

use crate::picture;

mod data;
pub mod out;

pub use data::Dropped;

/// The app's window, once `watch` has it.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Our own pictures are being dragged out: they are not taken back in as new ones.
static OUT: AtomicBool = AtomicBool::new(false);

fn window() -> Option<HWND> {
    let handle = WINDOW.load(Ordering::Relaxed);
    (handle != 0).then(|| HWND(handle as *mut std::ffi::c_void))
}

/// Something that was dropped, and where: pixels from the window's top left.
pub struct Landed {
    pub what: Dropped,
    pub at: [i32; 2],
}

/// Clipboard format numbers of the kinds that are taken.
#[derive(Clone, Copy)]
struct Formats {
    list: Option<u16>,
    contents: Option<u16>,
    png: Option<u16>,
    url: Option<u16>,
}

fn named(name: &str) -> Option<u16> {
    u16::try_from(clipboard_win::register_format(name)?.get()).ok()
}

fn format(id: u16, index: i32, tymed: i32) -> FORMATETC {
    FORMATETC { cfFormat: id, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: index, tymed: tymed as u32 }
}

/// Data handed over by the source; released when done with.
struct Medium(STGMEDIUM);

impl Drop for Medium {
    fn drop(&mut self) {
        // SAFETY: the medium came from `GetData` and is released once
        unsafe { ReleaseStgMedium(&mut self.0) }
    }
}

/// The bytes of a global memory block, if there are any and no more than `most`.
fn global(handle: HGLOBAL, most: usize) -> Option<Vec<u8>> {
    // SAFETY: `handle` belongs to a medium that is alive; the size is that of the block
    unsafe {
        let size = GlobalSize(handle);
        if size == 0 || size > most {
            return None;
        }
        let start = GlobalLock(handle);
        if start.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(start.cast::<u8>(), size).to_vec();
        // an "error" here only says that no lock is left
        let _ = GlobalUnlock(handle);
        Some(bytes)
    }
}

/// All of a stream, from its start, if no more than `most`.
fn stream(from: &IStream, most: usize) -> Option<Vec<u8>> {
    // SAFETY: `Read` is given a buffer and its true length
    unsafe {
        // some streams cannot seek, and are at their start anyway
        let _ = from.Seek(0, STREAM_SEEK_SET, None);
        let mut bytes = Vec::new();
        let mut part = vec![0u8; 1 << 16];
        loop {
            let mut got = 0u32;
            let result = from.Read(part.as_mut_ptr().cast(), part.len() as u32, Some(&mut got));
            if result.is_err() {
                return None;
            }
            if got == 0 {
                return (!bytes.is_empty()).then_some(bytes);
            }
            bytes.extend_from_slice(part.get(..got as usize)?);
            if bytes.len() > most {
                return None;
            }
        }
    }
}

/// The data of one format, as bytes.
fn bytes(data: &IDataObject, id: u16, index: i32, most: usize) -> Option<Vec<u8>> {
    let wanted = format(id, index, TYMED_HGLOBAL.0 | TYMED_ISTREAM.0);
    // SAFETY: the union field read is the one that `tymed` names
    unsafe {
        let medium = Medium(data.GetData(&wanted).ok()?);
        if medium.0.tymed == TYMED_HGLOBAL.0 as u32 {
            global(medium.0.u.hGlobal, most)
        } else if medium.0.tymed == TYMED_ISTREAM.0 as u32 {
            stream((*medium.0.u.pstm).as_ref()?, most)
        } else {
            None
        }
    }
}

/// The files on the clipboard, as Explorer's `Copy` leaves them.
pub fn clipboard_files() -> Vec<PathBuf> {
    // SAFETY: the window's thread has OLE set up (`watch`); the object is released when dropped
    unsafe { OleGetClipboard() }.map_or_else(|_| Vec::new(), |data| files(&data))
}

/// The paths of real files.
fn files(data: &IDataObject) -> Vec<PathBuf> {
    let wanted = format(CF_HDROP.0, -1, TYMED_HGLOBAL.0);
    // SAFETY: a `CF_HDROP` medium of this kind holds a drop handle, valid while the medium is
    unsafe {
        let Ok(medium) = data.GetData(&wanted) else { return Vec::new() };
        let medium = Medium(medium);
        let drop = HDROP(medium.0.u.hGlobal.0);
        let count = DragQueryFileW(drop, u32::MAX, None);
        (0..count)
            .filter_map(|i| {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let length = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                let name = name.get(..length)?;
                (!name.is_empty()).then(|| PathBuf::from(OsString::from_wide(name)))
            })
            .collect()
    }
}

/// The first kind, best first, that gives something.
fn take(data: &IDataObject, formats: Formats) -> Option<Dropped> {
    let paths = files(data);
    if !paths.is_empty() {
        return Some(Dropped::Files(paths));
    }
    let list = formats.list.and_then(|id| bytes(data, id, -1, picture::MOST_BYTES)).unwrap_or_default();
    let listed = data::listed(&list);
    let mut room = picture::MOST_BYTES;
    let mut held = Vec::new();
    for file in &listed {
        // one that cannot be read stays in, empty, so that it is said
        let mut read = formats.contents.and_then(|id| bytes(data, id, file.index, room)).unwrap_or_default();
        // a memory block may be larger than the file in it
        if let Some(size) = file.size.and_then(|s| usize::try_from(s).ok()) {
            read.truncate(size);
        }
        room = room.saturating_sub(read.len());
        held.push((file.name.clone(), read));
    }
    if held.iter().any(|(_, read)| !read.is_empty()) {
        let over = data::over(&list);
        if over > 0 {
            held.push((format!("{over} more files"), Vec::new()));
        }
        return Some(Dropped::Virtual(held));
    }
    if let Some(png) = formats.png.and_then(|id| bytes(data, id, -1, picture::MOST_BYTES)) {
        if picture::known(&png) {
            return Some(Dropped::Picture(png));
        }
    }
    let text = [formats.url, Some(CF_UNICODETEXT.0)].into_iter().flatten().find_map(|id| {
        let text = data::wide(&bytes(data, id, -1, picture::MOST_BYTES)?);
        (!text.trim().is_empty()).then_some(text)
    });
    // files were listed but none could be read: said, not passed over
    text.map(Dropped::Text).or_else(|| (!listed.is_empty()).then(|| Dropped::Virtual(Vec::new())))
}

/// Whether the drag holds any kind that is taken.
fn offers(data: &IDataObject, formats: Formats) -> bool {
    let ids = [Some(CF_HDROP.0), formats.list, formats.png, formats.url, Some(CF_UNICODETEXT.0)];
    // SAFETY: only asks, nothing is handed over
    ids.into_iter().flatten().any(|id| unsafe { data.QueryGetData(&format(id, -1, TYMED_HGLOBAL.0 | TYMED_ISTREAM.0)) }.0 == 0)
}

#[implement(IDropTarget, Agile = false)]
struct Target {
    window: HWND,
    formats: Formats,
    /// The drag over the window holds something that is taken.
    wanted: Cell<bool>,
    sent: Sender<Landed>,
    /// Gets the app to look at what was sent.
    wake: Box<dyn Fn()>,
}

impl Target {
    /// Answer the source: what will happen if the button is let go. It never loses its data.
    ///
    /// # Safety
    /// `effect` is the pointer that OLE gave to the callback.
    unsafe fn answer(&self, effect: *mut DROPEFFECT) {
        if let Some(effect) = unsafe { effect.as_mut() } {
            effect.0 = if self.wanted.get() { data::effect(effect.0) } else { 0 };
        }
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows_core::Result<()> {
        self.wanted.set(!OUT.load(Ordering::Relaxed) && data.as_ref().is_some_and(|data| offers(data, self.formats)));
        // SAFETY: given by OLE
        unsafe { self.answer(effect) };
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> windows_core::Result<()> {
        // SAFETY: given by OLE
        unsafe { self.answer(effect) };
        Ok(())
    }

    fn DragLeave(&self) -> windows_core::Result<()> {
        self.wanted.set(false);
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows_core::Result<()> {
        // SAFETY: given by OLE
        unsafe { self.answer(effect) };
        let Some(what) = data.as_ref().filter(|_| self.wanted.get()).and_then(|data| take(data, self.formats)) else {
            // SAFETY: given by OLE
            if let Some(effect) = unsafe { effect.as_mut() } {
                effect.0 = 0;
            }
            return Ok(());
        };
        let mut at = POINT { x: pt.x, y: pt.y };
        // SAFETY: the window is the one this target was registered for
        let _ = unsafe { ScreenToClient(self.window, &mut at) };
        // nobody is listening if the app is closing
        let _ = self.sent.send(Landed { what, at: [at.x, at.y] });
        (self.wake)();
        Ok(())
    }
}

/// Take drops on `window` from now on. Called once, on the window's thread.
pub fn watch(window: &impl HasWindowHandle, wake: impl Fn() + 'static) -> Result<Receiver<Landed>, String> {
    let handle = window.window_handle().map_err(|e| e.to_string())?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return Err("not a Windows window".into()) };
    let window = HWND(handle.hwnd.get() as *mut std::ffi::c_void);
    WINDOW.store(handle.hwnd.get(), Ordering::Relaxed);
    let formats = Formats {
        list: named("FileGroupDescriptorW"),
        contents: named("FileContents"),
        png: named("PNG"),
        url: named("UniformResourceLocatorW"),
    };
    let (sent, landed) = mpsc::channel();
    let target: IDropTarget = Target { window, formats, wanted: Cell::new(false), sent, wake: Box::new(wake) }.into();
    // SAFETY: called on the thread that runs the window's messages; OLE keeps its own
    // reference to the target for as long as the window lives
    unsafe {
        OleInitialize(None).map_err(|e| e.message())?;
        RegisterDragDrop(window, &target).map_err(|e| e.message())?;
    }
    Ok(landed)
}
