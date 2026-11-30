//! PulseAudio simple API loaded with `dlopen`.
//!
//! Building never needs PulseAudio or ALSA headers, and the backend never
//! pretends to work: a missing library, missing symbol or failed stream reports
//! the real loader/server text through [`crate::AudioStatus::Unavailable`].

use std::ffi::CStr;
use std::os::raw::{c_char, c_int, c_void};
use std::ptr;

use libc::{dlclose, dlerror, dlopen, dlsym, RTLD_LOCAL, RTLD_NOW};

/// Advertised once the stream is open, for [`crate::AudioStatus::Ready`].
pub const BACKEND_LABEL: &str = "PulseAudio (pa_simple; S16LE 48 kHz mono)";

const PA_STREAM_PLAYBACK: c_int = 1;
const PA_SAMPLE_S16LE: c_int = 3;
const BUFFER_BYTES: u32 = 4_800; // 50 ms of mono S16LE audio

type PaSimpleNew = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    c_int,
    *const c_char,
    *const c_char,
    *const PaSampleSpec,
    *const c_void,
    *const PaBufferAttr,
    *mut c_int,
) -> *mut c_void;
type PaSimpleWrite = unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int;
type PaSimpleDrain = unsafe extern "C" fn(*mut c_void, *mut c_int) -> c_int;
type PaSimpleFree = unsafe extern "C" fn(*mut c_void);
type PaStrError = unsafe extern "C" fn(c_int) -> *const c_char;

#[repr(C)]
struct PaSampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct PaBufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

struct Symbols {
    new: PaSimpleNew,
    write: PaSimpleWrite,
    drain: PaSimpleDrain,
    free: PaSimpleFree,
    strerror: Option<PaStrError>,
}

/// One open playback stream. Owned by the render thread only.
pub struct Backend {
    simple_lib: *mut c_void,
    pulse_lib: *mut c_void,
    symbols: Symbols,
    stream: *mut c_void,
}

impl Backend {
    /// Load the library and open a mono 48 kHz S16LE stream.
    pub fn open() -> Result<Self, String> {
        let simple_lib = open_library(name(b"libpulse-simple.so.0\0")?)?;
        let pulse_lib = open_library(name(b"libpulse.so.0\0")?).unwrap_or(ptr::null_mut());
        let symbols = match unsafe { resolve(simple_lib, pulse_lib) } {
            Ok(symbols) => symbols,
            Err(reason) => {
                unsafe {
                    dlclose(simple_lib);
                    if !pulse_lib.is_null() {
                        dlclose(pulse_lib);
                    }
                }
                return Err(reason);
            }
        };
        let stream = match unsafe { create_stream(&symbols) } {
            Ok(stream) => stream,
            Err(reason) => {
                unsafe {
                    dlclose(simple_lib);
                    if !pulse_lib.is_null() {
                        dlclose(pulse_lib);
                    }
                }
                return Err(reason);
            }
        };
        Ok(Self {
            simple_lib,
            pulse_lib,
            symbols,
            stream,
        })
    }

    /// Write interleaved S16LE bytes; negative results are PulseAudio errno.
    pub fn write(&self, data: &[u8]) -> Result<(), String> {
        let mut error: c_int = 0;
        let result = unsafe {
            (self.symbols.write)(self.stream, data.as_ptr().cast(), data.len(), &mut error)
        };
        if result < 0 {
            return Err(self.error_text("pa_simple_write", error));
        }
        Ok(())
    }

    /// Flush the server-side buffer.
    pub fn drain(&self) -> Result<(), String> {
        let mut error: c_int = 0;
        let result = unsafe { (self.symbols.drain)(self.stream, &mut error) };
        if result < 0 {
            return Err(self.error_text("pa_simple_drain", error));
        }
        Ok(())
    }

    fn error_text(&self, operation: &str, code: c_int) -> String {
        format!(
            "{operation} failed: {}",
            describe(self.symbols.strerror, code)
        )
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        if !self.stream.is_null() {
            unsafe {
                let mut error: c_int = 0;
                let _ = (self.symbols.drain)(self.stream, &mut error);
                (self.symbols.free)(self.stream);
            }
            self.stream = ptr::null_mut();
        }
        unsafe {
            if !self.simple_lib.is_null() {
                dlclose(self.simple_lib);
            }
            if !self.pulse_lib.is_null() {
                dlclose(self.pulse_lib);
            }
        }
    }
}

fn name(bytes: &'static [u8]) -> Result<&'static CStr, String> {
    CStr::from_bytes_with_nul(bytes).map_err(|error| error.to_string())
}

fn open_library(library: &CStr) -> Result<*mut c_void, String> {
    let handle = unsafe { dlopen(library.as_ptr(), RTLD_NOW | RTLD_LOCAL) };
    if handle.is_null() {
        Err(last_dl_error())
    } else {
        Ok(handle)
    }
}

fn last_dl_error() -> String {
    let message = unsafe { dlerror() };
    if message.is_null() {
        "unknown dlopen/dlsym failure".to_string()
    } else {
        unsafe { CStr::from_ptr(message) }
            .to_string_lossy()
            .into_owned()
    }
}

unsafe fn resolve(simple_lib: *mut c_void, pulse_lib: *mut c_void) -> Result<Symbols, String> {
    let strerror = unsafe { try_symbol(simple_lib, b"pa_strerror\0") }.or_else(|| {
        if pulse_lib.is_null() {
            None
        } else {
            unsafe { try_symbol(pulse_lib, b"pa_strerror\0") }
        }
    });
    Ok(Symbols {
        new: unsafe { required_symbol(simple_lib, b"pa_simple_new\0")? },
        write: unsafe { required_symbol(simple_lib, b"pa_simple_write\0")? },
        drain: unsafe { required_symbol(simple_lib, b"pa_simple_drain\0")? },
        free: unsafe { required_symbol(simple_lib, b"pa_simple_free\0")? },
        strerror,
    })
}

unsafe fn try_symbol<T: Copy>(library: *mut c_void, symbol: &[u8]) -> Option<T> {
    let symbol = CStr::from_bytes_with_nul(symbol).ok()?;
    let pointer = unsafe { dlsym(library, symbol.as_ptr()) };
    if pointer.is_null() {
        None
    } else {
        Some(unsafe { std::mem::transmute_copy(&pointer) })
    }
}

unsafe fn required_symbol<T: Copy>(library: *mut c_void, symbol: &[u8]) -> Result<T, String> {
    let symbol = CStr::from_bytes_with_nul(symbol).map_err(|error| error.to_string())?;
    let pointer = unsafe { dlsym(library, symbol.as_ptr()) };
    if pointer.is_null() {
        return Err(format!(
            "libpulse-simple.so.0 lacks {}",
            symbol.to_string_lossy()
        ));
    }
    Ok(unsafe { std::mem::transmute_copy(&pointer) })
}

unsafe fn create_stream(symbols: &Symbols) -> Result<*mut c_void, String> {
    let application = name(b"PianoSteno\0")?;
    let stream_name = name(b"piano\0")?;
    let spec = PaSampleSpec {
        format: PA_SAMPLE_S16LE,
        rate: 48_000,
        channels: 1,
    };
    let attr = PaBufferAttr {
        maxlength: u32::MAX,
        tlength: BUFFER_BYTES,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize: u32::MAX,
    };
    let mut error: c_int = 0;
    let stream = unsafe {
        (symbols.new)(
            ptr::null(),
            application.as_ptr(),
            PA_STREAM_PLAYBACK,
            ptr::null(),
            stream_name.as_ptr(),
            &spec,
            ptr::null(),
            &attr,
            &mut error,
        )
    };
    if stream.is_null() {
        return Err(format!(
            "pa_simple_new failed: {}",
            describe(symbols.strerror, error)
        ));
    }
    Ok(stream)
}

fn describe(strerror: Option<PaStrError>, code: c_int) -> String {
    if let Some(strerror) = strerror {
        let message = unsafe { strerror(code) };
        if !message.is_null() {
            let message = unsafe { CStr::from_ptr(message) }.to_string_lossy();
            return format!("{message} (code {code})");
        }
    }
    format!("PulseAudio error code {code}")
}
