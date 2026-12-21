use std::{
    cell::RefCell,
    collections::HashMap,
    mem::{size_of, zeroed},
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::mpsc::{channel, Receiver, Sender},
};
use windows::{
    core::PCWSTR,
    Win32::{Foundation::SIZE, System::Com::*, UI::Shell::*},
};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::*,
    UI::WindowsAndMessaging::{PostMessageW, WM_APP},
};

pub const READY: u32 = WM_APP + 28;
type Key = (PathBuf, i32);
struct Thumbnail(usize);
impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0 as _);
        }
    }
}
struct Cache {
    request: Sender<Key>,
    result: Receiver<(Key, Option<Thumbnail>)>,
    images: HashMap<Key, Option<Thumbnail>>,
}
thread_local! {static CACHE:RefCell<Option<Cache>>=const{RefCell::new(None)};}

unsafe fn fetch(path: &Path, size: i32) -> Option<Thumbnail> {
    let factory: IShellItemImageFactory =
        SHCreateItemFromParsingName(PCWSTR(crate::wide(path).as_ptr()), None).ok()?;
    let bitmap = factory
        .GetImage(SIZE { cx: size, cy: size }, SIIGBF_THUMBNAILONLY)
        .ok()?;
    Some(Thumbnail(bitmap.0 as usize))
}
pub fn init(owner: HWND) {
    let (request, work) = channel::<Key>();
    let (send, result) = channel();
    let owner = owner as usize;
    std::thread::spawn(move || unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        for key in work {
            let image = fetch(&key.0, key.1);
            if send.send((key, image)).is_err() {
                break;
            }
            PostMessageW(owner as HWND, READY, 0, 0);
        }
        CoUninitialize();
    });
    CACHE.with(|c| {
        *c.borrow_mut() = Some(Cache {
            request,
            result,
            images: HashMap::new(),
        })
    });
}
pub fn receive() {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let Some(cache) = c.as_mut() else { return };
        while let Ok((key, value)) = cache.result.try_recv() {
            if let Some(slot) = cache.images.get_mut(&key) {
                *slot = value
            }
        }
    });
}
pub unsafe fn draw(dc: HDC, path: &Path, x: i32, y: i32, size: i32) -> bool {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let Some(cache) = c.as_mut() else {
            return false;
        };
        let key = (path.to_owned(), size);
        if !cache.images.contains_key(&key) {
            if cache.images.len() >= 512 {
                cache.images.clear()
            }
            let _ = cache.request.send(key.clone());
            cache.images.insert(key, None);
            return false;
        }
        let Some(Some(image)) = cache.images.get(&key) else {
            return false;
        };
        let mut meta: BITMAP = zeroed();
        if GetObjectW(
            image.0 as _,
            size_of::<BITMAP>() as _,
            (&mut meta as *mut BITMAP).cast(),
        ) == 0
        {
            return false;
        }
        let (w, h) = (meta.bmWidth, meta.bmHeight.abs());
        if w < 1 || h < 1 {
            return false;
        }
        let (tw, th) = ((w * size / w.max(h)).max(1), (h * size / w.max(h)).max(1));
        let src = CreateCompatibleDC(null_mut());
        let old = SelectObject(src, image.0 as _);
        let ok = AlphaBlend(
            dc,
            x + (size - tw) / 2,
            y + (size - th) / 2,
            tw,
            th,
            src,
            0,
            0,
            w,
            h,
            BLENDFUNCTION {
                BlendOp: 0,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            },
        );
        SelectObject(src, old);
        DeleteDC(src);
        ok != 0
    })
}
