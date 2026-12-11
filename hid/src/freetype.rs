//! Text through FreeType and raqm, the libraries Pillow draws text with, loaded at runtime, so glyph shapes and
//! positions come out exactly as Pillow's, and programs that never draw text don't need them installed.
//!
//! raqm lays a string out (bidirectional order, script runs and HarfBuzz shaping); FreeType hints and rasterizes each
//! glyph. Only the public, long-stable parts of FreeType's structures are read here.

use std::ffi::{CString, c_char, c_int, c_long, c_short, c_uchar, c_uint, c_ushort, c_void};
use std::path::Path;

#[repr(C)]
struct Generic {
    data: *mut c_void,
    finalizer: *mut c_void,
}

#[repr(C)]
#[derive(Default)]
struct BBox {
    x_min: c_long,
    y_min: c_long,
    x_max: c_long,
    y_max: c_long,
}

/// FT_FaceRec, up to the fields read here.
#[repr(C)]
struct FaceRec {
    num_faces: c_long,
    face_index: c_long,
    face_flags: c_long,
    style_flags: c_long,
    num_glyphs: c_long,
    family_name: *mut c_char,
    style_name: *mut c_char,
    num_fixed_sizes: c_int,
    available_sizes: *mut c_void,
    num_charmaps: c_int,
    charmaps: *mut c_void,
    generic: Generic,
    bbox: BBox,
    units_per_em: c_ushort,
    ascender: c_short,
    descender: c_short,
    height: c_short,
    max_advance_width: c_short,
    max_advance_height: c_short,
    underline_position: c_short,
    underline_thickness: c_short,
    glyph: *mut GlyphSlotRec,
    size: *mut SizeRec,
}

#[repr(C)]
struct SizeMetrics {
    x_ppem: c_ushort,
    y_ppem: c_ushort,
    x_scale: c_long,
    y_scale: c_long,
    ascender: c_long,
    descender: c_long,
    height: c_long,
    max_advance: c_long,
}

#[repr(C)]
struct SizeRec {
    face: *mut FaceRec,
    generic: Generic,
    metrics: SizeMetrics,
}

#[repr(C)]
struct Bitmap {
    rows: c_uint,
    width: c_uint,
    pitch: c_int,
    buffer: *mut u8,
    num_grays: c_ushort,
    pixel_mode: c_uchar,
    palette_mode: c_uchar,
    palette: *mut c_void,
}

/// FT_GlyphSlotRec, up to the fields read here.
#[repr(C)]
struct GlyphSlotRec {
    library: *mut c_void,
    face: *mut FaceRec,
    next: *mut c_void,
    glyph_index: c_uint,
    generic: Generic,
    metrics: [c_long; 8],
    linear_hori_advance: c_long,
    linear_vert_advance: c_long,
    advance: [c_long; 2],
    format: c_uint,
    bitmap: Bitmap,
    bitmap_left: c_int,
    bitmap_top: c_int,
}

#[repr(C)]
struct SizeRequest {
    kind: c_int,
    width: c_long,
    height: c_long,
    hori_resolution: c_uint,
    vert_resolution: c_uint,
}

/// raqm_glyph_t.
#[repr(C)]
struct RaqmGlyph {
    index: c_uint,
    x_advance: c_int,
    y_advance: c_int,
    x_offset: c_int,
    y_offset: c_int,
    cluster: u32,
    face: *mut FaceRec,
}

const LOAD_RENDER: i32 = 1 << 2;
const LOAD_TARGET_MONO: i32 = 2 << 16;
const BBOX_PIXELS: c_uint = 3;
const PIXEL_MODE_MONO: c_uchar = 1;
const RAQM_DIRECTION_DEFAULT: c_int = 0;
const RAQM_DIRECTION_RTL: c_int = 1;

type Init = unsafe extern "C" fn(*mut *mut c_void) -> c_int;
type NewFace = unsafe extern "C" fn(*mut c_void, *const c_char, c_long, *mut *mut FaceRec) -> c_int;
type RequestSize = unsafe extern "C" fn(*mut FaceRec, *mut SizeRequest) -> c_int;
type LoadGlyph = unsafe extern "C" fn(*mut FaceRec, c_uint, i32) -> c_int;
type GetGlyph = unsafe extern "C" fn(*mut GlyphSlotRec, *mut *mut c_void) -> c_int;
type GlyphCBox = unsafe extern "C" fn(*mut c_void, c_uint, *mut BBox);
type DoneGlyph = unsafe extern "C" fn(*mut c_void);
type DoneFace = unsafe extern "C" fn(*mut FaceRec) -> c_int;
type DoneLibrary = unsafe extern "C" fn(*mut c_void) -> c_int;
type RaqmCreate = unsafe extern "C" fn() -> *mut c_void;
type RaqmSetText = unsafe extern "C" fn(*mut c_void, *const u32, usize) -> bool;
type RaqmSetDirection = unsafe extern "C" fn(*mut c_void, c_int) -> bool;
type RaqmSetFace = unsafe extern "C" fn(*mut c_void, *mut FaceRec) -> bool;
type RaqmLayout = unsafe extern "C" fn(*mut c_void) -> bool;
type RaqmGlyphs = unsafe extern "C" fn(*mut c_void, *mut usize) -> *mut RaqmGlyph;
type RaqmDestroy = unsafe extern "C" fn(*mut c_void);
type RaqmVersion = unsafe extern "C" fn() -> *const c_char;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FontError {
    /// FreeType or raqm isn't installed; the library's file name.
    NoLibrary(&'static str),
    /// FreeType refused: the operation and its error code.
    FreeType(&'static str, i32),
    /// raqm couldn't lay the text out.
    Layout,
}

impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FontError::NoLibrary(name) => write!(f, "{name} isn't installed"),
            FontError::FreeType(what, code) => write!(f, "FreeType couldn't {what} (error {code})"),
            FontError::Layout => f.write_str("raqm couldn't lay the text out"),
        }
    }
}

impl std::error::Error for FontError {}

struct Library(*mut c_void);

impl Library {
    fn open(name: &'static str) -> Result<Library, FontError> {
        let soname = CString::new(name).expect("no NUL in a library name");
        // SAFETY: dlopen with a NUL-terminated name; a null result is handled before it's wrapped.
        let handle = unsafe { libc::dlopen(soname.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
        if handle.is_null() { Err(FontError::NoLibrary(name)) } else { Ok(Library(handle)) }
    }

    fn get<T: Copy>(&self, name: &str, library: &'static str) -> Result<T, FontError> {
        let symbol = CString::new(name).expect("no NUL in a symbol name");
        // SAFETY: a live handle from dlopen and a NUL-terminated name.
        let found = unsafe { libc::dlsym(self.0, symbol.as_ptr()) };
        if found.is_null() {
            return Err(FontError::NoLibrary(library));
        }
        assert_eq!(size_of::<T>(), size_of::<*mut c_void>(), "a function pointer");
        // SAFETY: the symbol is the library function of that name, whose C signature T spells out.
        Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&found) })
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: a handle from dlopen, closed once, after everything made through it is gone.
        unsafe { libc::dlclose(self.0) };
    }
}

/// FreeType and raqm, loaded.
pub struct Text {
    library: *mut c_void,
    new_face: NewFace,
    request_size: RequestSize,
    load_glyph: LoadGlyph,
    get_glyph: GetGlyph,
    glyph_cbox: GlyphCBox,
    done_glyph: DoneGlyph,
    done_face: DoneFace,
    done_library: DoneLibrary,
    raqm_create: RaqmCreate,
    raqm_set_string: RaqmSetText,
    raqm_set_direction: RaqmSetDirection,
    raqm_set_face: RaqmSetFace,
    raqm_layout: RaqmLayout,
    raqm_glyphs: RaqmGlyphs,
    raqm_destroy: RaqmDestroy,
    /// raqm_version_string, which raqm 0.7 and newer have.
    raqm_version: Option<RaqmVersion>,
    // dropped last, after the FreeType library they hold is done
    _raqm: Library,
    _freetype: Library,
}

/// One glyph of a laid-out string, positions in 1/64 pixel, as raqm gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub index: u32,
    pub x_advance: i32,
    pub y_advance: i32,
    pub x_offset: i32,
    pub y_offset: i32,
}

/// A glyph rasterized at 1 bit per pixel: where its top-left sits from the pen, and its rows of pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mono {
    pub left: i32,
    pub top: i32,
    pub width: usize,
    pub rows: Vec<Vec<bool>>,
}

/// A font file at one size.
pub struct Face<'a> {
    text: &'a Text,
    face: *mut FaceRec,
}

impl Text {
    pub fn load() -> Result<Text, FontError> {
        const FT: &str = "libfreetype.so.6";
        const RAQM: &str = "libraqm.so.0";
        let freetype = Library::open(FT)?;
        let raqm = Library::open(RAQM)?;
        let init: Init = freetype.get("FT_Init_FreeType", FT)?;
        let mut library = std::ptr::null_mut();
        // SAFETY: library receives a new FreeType instance.
        let error = unsafe { init(&raw mut library) };
        if error != 0 {
            return Err(FontError::FreeType("start", error));
        }
        Ok(Text {
            library,
            new_face: freetype.get("FT_New_Face", FT)?,
            request_size: freetype.get("FT_Request_Size", FT)?,
            load_glyph: freetype.get("FT_Load_Glyph", FT)?,
            get_glyph: freetype.get("FT_Get_Glyph", FT)?,
            glyph_cbox: freetype.get("FT_Glyph_Get_CBox", FT)?,
            done_glyph: freetype.get("FT_Done_Glyph", FT)?,
            done_face: freetype.get("FT_Done_Face", FT)?,
            done_library: freetype.get("FT_Done_FreeType", FT)?,
            raqm_create: raqm.get("raqm_create", RAQM)?,
            raqm_set_string: raqm.get("raqm_set_text", RAQM)?,
            raqm_set_direction: raqm.get("raqm_set_par_direction", RAQM)?,
            raqm_set_face: raqm.get("raqm_set_freetype_face", RAQM)?,
            raqm_layout: raqm.get("raqm_layout", RAQM)?,
            raqm_glyphs: raqm.get("raqm_get_glyphs", RAQM)?,
            raqm_destroy: raqm.get("raqm_destroy", RAQM)?,
            raqm_version: raqm.get("raqm_version_string", RAQM).ok(),
            _raqm: raqm,
            _freetype: freetype,
        })
    }

    /// raqm's version, like 0.10.1.
    pub fn raqm_version(&self) -> Option<String> {
        let version = self.raqm_version?;
        // SAFETY: raqm returns a NUL-terminated string it owns, valid while it's loaded.
        let text = unsafe { std::ffi::CStr::from_ptr(version()) };
        Some(text.to_string_lossy().into_owned())
    }

    /// Face `index` of a font file, at `size` pixels, sized as Pillow sizes it.
    pub fn face(&self, path: &Path, index: i64, size: u32) -> Result<Face<'_>, FontError> {
        use std::os::unix::ffi::OsStrExt;
        let path = CString::new(path.as_os_str().as_bytes()).map_err(|_| FontError::FreeType("open the font", 1))?;
        let mut face = std::ptr::null_mut();
        // SAFETY: library is live, path NUL-terminated, face receives the new face.
        let error = unsafe { (self.new_face)(self.library, path.as_ptr(), index as c_long, &raw mut face) };
        if error != 0 {
            return Err(FontError::FreeType("open the font", error));
        }
        let face = Face { text: self, face };
        let mut request = SizeRequest {
            kind: 0, // nominal
            width: c_long::from(size) * 64,
            height: c_long::from(size) * 64,
            hori_resolution: 0,
            vert_resolution: 0,
        };
        // SAFETY: face is live, request a valid size request.
        let error = unsafe { (self.request_size)(face.face, &raw mut request) };
        if error != 0 {
            return Err(FontError::FreeType("set the size", error));
        }
        Ok(face)
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        // SAFETY: the instance from FT_Init_FreeType; every face made from it borrowed this and is gone.
        unsafe { (self.done_library)(self.library) };
    }
}

impl Face<'_> {
    fn metrics(&self) -> &SizeMetrics {
        // SAFETY: a live face has a live size object once its size is set.
        unsafe { &(*(*self.face).size).metrics }
    }

    /// Ascender, descender and line height at this size, in 1/64 pixel.
    #[allow(clippy::unnecessary_cast)] // c_long is only i64 on 64-bit targets
    pub fn line_metrics(&self) -> (i64, i64, i64) {
        let m = self.metrics();
        (m.ascender as i64, m.descender as i64, m.height as i64)
    }

    /// Lays a string out with raqm, right to left or in its own direction.
    pub fn layout(&self, text: &str, rtl: bool) -> Result<Vec<Glyph>, FontError> {
        let units: Vec<u32> = text.chars().map(u32::from).collect();
        if units.is_empty() {
            return Ok(Vec::new()); // raqm refuses empty text; Pillow lays out nothing
        }
        let t = self.text;
        // SAFETY: no arguments; a null result is handled.
        let rq = unsafe { (t.raqm_create)() };
        if rq.is_null() {
            return Err(FontError::Layout);
        }
        let direction = if rtl { RAQM_DIRECTION_RTL } else { RAQM_DIRECTION_DEFAULT };
        let mut count = 0;
        // SAFETY: rq is live; units holds units.len() code points; face is live; count receives the glyph count, and
        // the glyphs stay valid until raqm_destroy.
        let glyphs = unsafe {
            let ready = (t.raqm_set_string)(rq, units.as_ptr(), units.len())
                && (t.raqm_set_direction)(rq, direction)
                && (t.raqm_set_face)(rq, self.face)
                && (t.raqm_layout)(rq);
            let found = if ready { (t.raqm_glyphs)(rq, &raw mut count) } else { std::ptr::null_mut() };
            let glyphs = if found.is_null() { None } else { Some(std::slice::from_raw_parts(found, count)) };
            let copied = glyphs.map(|g| {
                g.iter()
                    .map(|g| Glyph {
                        index: g.index,
                        x_advance: g.x_advance,
                        y_advance: g.y_advance,
                        x_offset: g.x_offset,
                        y_offset: g.y_offset,
                    })
                    .collect::<Vec<_>>()
            });
            (t.raqm_destroy)(rq);
            copied
        };
        glyphs.ok_or(FontError::Layout)
    }

    fn load(&self, glyph: u32, flags: i32) -> Result<&GlyphSlotRec, FontError> {
        // SAFETY: face is live; the slot it points to holds the loaded glyph until the next load.
        unsafe {
            let error = (self.text.load_glyph)(self.face, glyph, flags);
            if error != 0 {
                return Err(FontError::FreeType("load a glyph", error));
            }
            Ok(&*(*self.face).glyph)
        }
    }

    /// A glyph's outline box in whole pixels (FT_GLYPH_BBOX_PIXELS), hinted for black and white or for grey.
    #[allow(clippy::unnecessary_cast)] // c_long is only i64 on 64-bit targets
    pub fn cbox(&self, glyph: u32, mono: bool) -> Result<[i64; 4], FontError> {
        self.load(glyph, if mono { LOAD_TARGET_MONO } else { 0 })?;
        let mut copy = std::ptr::null_mut();
        // SAFETY: the face's slot holds the glyph just loaded; copy receives a glyph that's freed below.
        unsafe {
            let error = (self.text.get_glyph)((*self.face).glyph, &raw mut copy);
            if error != 0 {
                return Err(FontError::FreeType("copy a glyph", error));
            }
            let mut b = BBox::default();
            (self.text.glyph_cbox)(copy, BBOX_PIXELS, &raw mut b);
            (self.text.done_glyph)(copy);
            Ok([b.x_min as i64, b.y_min as i64, b.x_max as i64, b.y_max as i64])
        }
    }

    /// A glyph hinted for black and white and rasterized at 1 bit per pixel.
    pub fn mono(&self, glyph: u32) -> Result<Mono, FontError> {
        let slot = self.load(glyph, LOAD_TARGET_MONO | LOAD_RENDER)?;
        let bitmap = &slot.bitmap;
        let width = bitmap.width as usize;
        let rows = if bitmap.buffer.is_null() || bitmap.pixel_mode != PIXEL_MODE_MONO {
            Vec::new()
        } else {
            (0..bitmap.rows as isize)
                .map(|row| {
                    // SAFETY: each of the bitmap's rows starts `pitch` bytes after the last and holds `width` bits.
                    let line = unsafe { bitmap.buffer.offset(row * bitmap.pitch as isize) };
                    (0..width)
                        .map(|x| {
                            // SAFETY: x / 8 is inside the row's width in bits.
                            let byte = unsafe { *line.add(x / 8) };
                            byte >> (7 - x % 8) & 1 == 1
                        })
                        .collect()
                })
                .collect()
        };
        Ok(Mono { left: slot.bitmap_left, top: slot.bitmap_top, width, rows })
    }
}

impl Drop for Face<'_> {
    fn drop(&mut self) {
        // SAFETY: the face from FT_New_Face, done once.
        unsafe { (self.text.done_face)(self.face) };
    }
}

#[cfg(test)]
mod tests {
    use super::{FontError, Text};
    use std::path::Path;

    #[test]
    fn a_missing_font_file_is_an_error() {
        match Text::load() {
            Ok(text) => {
                assert!(matches!(text.face(Path::new("/nonexistent.ttf"), 0, 13), Err(FontError::FreeType(..))));
            }
            Err(FontError::NoLibrary(_)) => {} // no FreeType or raqm here
            Err(other) => panic!("{other}"),
        }
    }
}
