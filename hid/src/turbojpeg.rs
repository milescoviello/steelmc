//! JPEG decoding through libjpeg-turbo's TurboJPEG library, loaded at runtime, so pictures come out exactly as the
//! same library gives them to Pillow (its accurate DCT and smooth chroma upsampling), and programs that never read a
//! JPEG don't need it installed.

use std::ffi::{CStr, c_char, c_int, c_ulong, c_void};

type Init = unsafe extern "C" fn() -> *mut c_void;
type Header =
    unsafe extern "C" fn(*mut c_void, *const u8, c_ulong, *mut c_int, *mut c_int, *mut c_int, *mut c_int) -> c_int;
type Decompress =
    unsafe extern "C" fn(*mut c_void, *const u8, c_ulong, *mut u8, c_int, c_int, c_int, c_int, c_int) -> c_int;
type ErrorText = unsafe extern "C" fn(*mut c_void) -> *const c_char;
type Destroy = unsafe extern "C" fn(*mut c_void) -> c_int;

const COLORSPACE_GRAY: c_int = 2;
const COLORSPACE_CMYK: c_int = 3;
const COLORSPACE_YCCK: c_int = 4;
const PIXEL_RGB: c_int = 0;
const PIXEL_GRAY: c_int = 6;

/// A decoded JPEG: grey, or RGB, one byte a channel.
#[derive(Debug)]
pub struct Jpeg {
    pub width: usize,
    pub height: usize,
    pub grey: bool,
    pub pixels: Vec<u8>,
}

#[derive(Debug)]
pub enum JpegError {
    /// libturbojpeg isn't installed.
    NoLibrary,
    /// A CMYK picture, which needs a colour conversion of its own.
    Cmyk,
    /// The library's reason the data didn't decode.
    Bad(String),
}

struct Library(*mut c_void);

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: a handle from dlopen, closed once.
        unsafe { libc::dlclose(self.0) };
    }
}

fn symbol<T>(library: &Library, name: &CStr) -> Result<T, JpegError> {
    // SAFETY: library is a live handle from dlopen and name a NUL-terminated string.
    let found = unsafe { libc::dlsym(library.0, name.as_ptr()) };
    if found.is_null() {
        return Err(JpegError::NoLibrary);
    }
    assert_eq!(size_of::<T>(), size_of::<*mut c_void>(), "a function pointer");
    // SAFETY: the symbol is the TurboJPEG function of that name, whose C signature T spells out.
    Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&found) })
}

/// Decodes a JPEG with TurboJPEG's defaults: the accurate integer DCT, and fancy upsampling.
pub fn decode_jpeg(data: &[u8]) -> Result<Jpeg, JpegError> {
    // SAFETY: dlopen with a NUL-terminated name; a null result is handled before it's wrapped.
    let handle = unsafe { libc::dlopen(c"libturbojpeg.so.0".as_ptr(), libc::RTLD_NOW) };
    if handle.is_null() {
        return Err(JpegError::NoLibrary);
    }
    let library = Library(handle);
    let init: Init = symbol(&library, c"tjInitDecompress")?;
    let header: Header = symbol(&library, c"tjDecompressHeader3")?;
    let decompress: Decompress = symbol(&library, c"tjDecompress2")?;
    let error_text: ErrorText = symbol(&library, c"tjGetErrorStr2")?;
    let destroy: Destroy = symbol(&library, c"tjDestroy")?;
    // SAFETY: takes no arguments; a null handle is handled.
    let handle = unsafe { init() };
    if handle.is_null() {
        return Err(JpegError::Bad("TurboJPEG didn't start".to_owned()));
    }
    let failure = || {
        // SAFETY: handle is live; the library returns a NUL-terminated message it owns.
        let text = unsafe { CStr::from_ptr(error_text(handle)) };
        JpegError::Bad(text.to_string_lossy().into_owned())
    };
    let size = c_ulong::try_from(data.len()).map_err(|_| JpegError::Bad("too large".to_owned()))?;
    let (mut width, mut height, mut subsampling, mut colorspace) = (0, 0, 0, 0);
    // SAFETY: data is valid for size bytes; the four outputs are live ints.
    let result = unsafe {
        header(handle, data.as_ptr(), size, &raw mut width, &raw mut height, &raw mut subsampling, &raw mut colorspace)
    };
    let decoded = if result != 0 {
        Err(failure())
    } else if colorspace == COLORSPACE_CMYK || colorspace == COLORSPACE_YCCK {
        Err(JpegError::Cmyk)
    } else {
        let grey = colorspace == COLORSPACE_GRAY;
        let (w, h) = (usize::try_from(width).unwrap_or(0), usize::try_from(height).unwrap_or(0));
        let mut pixels = vec![0; w * h * if grey { 1 } else { 3 }];
        let format = if grey { PIXEL_GRAY } else { PIXEL_RGB };
        // SAFETY: pixels holds width x height pixels of the requested format at a pitch of 0 (packed rows).
        let result =
            unsafe { decompress(handle, data.as_ptr(), size, pixels.as_mut_ptr(), width, 0, height, format, 0) };
        if result == 0 { Ok(Jpeg { width: w, height: h, grey, pixels }) } else { Err(failure()) }
    };
    // SAFETY: handle is live and not used after this.
    unsafe { destroy(handle) };
    decoded
}

#[cfg(test)]
mod tests {
    use super::{JpegError, decode_jpeg};

    #[test]
    fn data_that_is_not_a_jpeg_says_so() {
        match decode_jpeg(b"not a jpeg") {
            Err(JpegError::Bad(_) | JpegError::NoLibrary) => {}
            other => panic!("{other:?}"),
        }
    }
}
