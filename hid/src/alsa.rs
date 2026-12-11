//! A virtual MIDI port through the ALSA sequencer, with libasound loaded at runtime, so programs that never play MIDI
//! don't need it installed.

use std::ffi::{CString, c_char, c_int, c_uint, c_void};
use std::io;

type Open = unsafe extern "C" fn(*mut *mut c_void, *const c_char, c_int, c_int) -> c_int;
type SetName = unsafe extern "C" fn(*mut c_void, *const c_char) -> c_int;
type CreatePort = unsafe extern "C" fn(*mut c_void, *const c_char, c_uint, c_uint) -> c_int;
type ClientId = unsafe extern "C" fn(*mut c_void) -> c_int;
type Output = unsafe extern "C" fn(*mut c_void, *mut u8) -> c_int;
type Close = unsafe extern "C" fn(*mut c_void) -> c_int;

/// Why the port couldn't be made.
#[derive(Debug)]
pub enum MidiError {
    /// libasound (alsa-lib) isn't installed.
    NoLibrary,
    /// The sequencer wouldn't open: no permission for /dev/snd/seq, or no sequencer.
    NoSequencer,
}

pub struct Sequencer {
    library: *mut c_void,
    seq: *mut c_void,
    output: Output,
    close: Close,
    port: u8,
    pub client: i32,
}

/// The address of a symbol in a loaded library.
fn symbol(library: *mut c_void, name: &str) -> Option<*mut c_void> {
    let name = CString::new(name).ok()?;
    // SAFETY: library is a live handle from dlopen and name a NUL-terminated string.
    let found = unsafe { libc::dlsym(library, name.as_ptr()) };
    (!found.is_null()).then_some(found)
}

impl Sequencer {
    /// Opens the sequencer for output only, never blocking, as client `name` with one port others can subscribe to.
    pub fn open(name: &str) -> Result<Sequencer, MidiError> {
        let soname = c"libasound.so.2";
        // SAFETY: dlopen with a NUL-terminated name; a null result is handled.
        let library = unsafe { libc::dlopen(soname.as_ptr(), libc::RTLD_NOW) };
        if library.is_null() {
            return Err(MidiError::NoLibrary);
        }
        let find = |n: &str| symbol(library, n).ok_or(MidiError::NoLibrary);
        // SAFETY: each symbol is the libasound function of that name, whose C signature the type spells out.
        let (open, set_name, create_port, client_id, output, close) = unsafe {
            (
                std::mem::transmute::<*mut c_void, Open>(find("snd_seq_open")?),
                std::mem::transmute::<*mut c_void, SetName>(find("snd_seq_set_client_name")?),
                std::mem::transmute::<*mut c_void, CreatePort>(find("snd_seq_create_simple_port")?),
                std::mem::transmute::<*mut c_void, ClientId>(find("snd_seq_client_id")?),
                std::mem::transmute::<*mut c_void, Output>(find("snd_seq_event_output_direct")?),
                std::mem::transmute::<*mut c_void, Close>(find("snd_seq_close")?),
            )
        };
        let mut seq: *mut c_void = std::ptr::null_mut();
        // SAFETY: "default", output only (1), non-blocking (1); seq receives the handle.
        if unsafe { open(&raw mut seq, c"default".as_ptr(), 1, 1) } < 0 {
            return Err(MidiError::NoSequencer);
        }
        let name = CString::new(name).unwrap_or_default();
        let (read_and_subscribe, midi_application) = ((1 << 0) | (1 << 5), (1 << 1) | (1 << 20));
        // SAFETY: seq is open; name is NUL-terminated.
        let (port, client) = unsafe {
            set_name(seq, name.as_ptr());
            (create_port(seq, name.as_ptr(), read_and_subscribe, midi_application), client_id(seq))
        };
        Ok(Sequencer { library, seq, output, close, port: u8::try_from(port).unwrap_or(0), client })
    }

    pub fn port(&self) -> u8 {
        self.port
    }

    /// Sends one event of this type with 12 bytes of data straight to every subscriber.
    pub fn send(&mut self, kind: u8, data: &[u8; 12]) -> io::Result<()> {
        let (direct_queue, to_subscribers, unknown_port) = (253, 254, 253);
        // snd_seq_event_t: type, flags, tag, queue, time (8 bytes), source client and port, destination client and
        // port, then 12 bytes of data.
        let mut event = [0u8; 28];
        event[..4].copy_from_slice(&[kind, 0, 0, direct_queue]);
        event[12..16].copy_from_slice(&[0, self.port, to_subscribers, unknown_port]);
        event[16..].copy_from_slice(data);
        // SAFETY: seq is open and event is a whole snd_seq_event_t the call only reads.
        if unsafe { (self.output)(self.seq, event.as_mut_ptr()) } < 0 {
            return Err(io::Error::other("the sequencer refused the event"));
        }
        Ok(())
    }
}

impl Drop for Sequencer {
    fn drop(&mut self) {
        // SAFETY: seq was opened by this struct and is closed once; the library outlives it until dlclose.
        unsafe {
            (self.close)(self.seq);
            libc::dlclose(self.library);
        }
    }
}
