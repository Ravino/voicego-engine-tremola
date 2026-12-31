//! Stable C ABI v1 for the Tremola engine (`tremola_tts_*`).
//!
//! Opaque handles; out-pointer strings are released with
//! [`tremola_tts_string_free`]; `const char *` returns stay valid while the
//! owning handle lives; PCM callbacks receive borrowed mono S16LE samples
//! valid only during the call. Cancellation is thread-safe through
//! [`tremola_tts_stream_cancel`] and by returning 0 from the callback.

#![allow(non_camel_case_types)]

use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::mem::size_of;
use std::os::raw::{c_char, c_int, c_uint, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::{
    load_user_stress, resolve_pack_path, EngineChoice, Pack, StreamOutcome, SynthError,
    SynthOptions,
};

pub const TREMOLA_TTS_ABI_VERSION: c_uint = 1;

pub const TREMOLA_TTS_OK: c_int = 0;
pub const TREMOLA_TTS_ERR_INVALID: c_int = -1;
pub const TREMOLA_TTS_ERR_IO: c_int = -2;
pub const TREMOLA_TTS_ERR_SYNTH: c_int = -3;
pub const TREMOLA_TTS_ERR_CANCELLED: c_int = -4;
pub const TREMOLA_TTS_ERR_BUSY: c_int = -5;
pub const TREMOLA_TTS_ERR_PANIC: c_int = -6;

/// Minimum accepted `tremola_tts_params.struct_size`: all fields through
/// `volume` (legacy prefix callers get defaults for later fields).
pub const TREMOLA_TTS_PARAMS_MIN_SIZE: u32 = 44;

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::new("").expect("empty"));
}

fn set_error(msg: &str) {
    let clean: String = msg
        .chars()
        .map(|c| if c == '\0' { ' ' } else { c })
        .collect();
    LAST_ERROR.with(|slot| {
        *slot.borrow_mut() = CString::new(clean).unwrap_or_else(|_| CString::new("error").unwrap());
    });
}

fn clear_error() {
    LAST_ERROR.with(|slot| {
        *slot.borrow_mut() = CString::new("").expect("empty");
    });
}

fn map_error(e: SynthError) -> c_int {
    match e {
        SynthError::Invalid(s) => {
            set_error(&s);
            TREMOLA_TTS_ERR_INVALID
        }
        SynthError::Io(s) => {
            set_error(&s);
            TREMOLA_TTS_ERR_IO
        }
        SynthError::Synth(s) => {
            set_error(&s);
            TREMOLA_TTS_ERR_SYNTH
        }
    }
}

fn guard_int(f: impl FnOnce() -> c_int) -> c_int {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(v) => v,
        Err(_) => {
            set_error("panic inside tremola_tts");
            TREMOLA_TTS_ERR_PANIC
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct tremola_tts_params {
    pub struct_size: u32,
    pub voice: *const c_char,
    pub dict_path: *const c_char,
    pub timbre: i32,
    pub speed: i32,
    pub rate: f32,
    pub pitch: i32,
    pub volume: i32,
    pub engine: *const c_char,
    pub chunk_samples: u32,
    pub flags: u32,
    pub reserved: [u32; 4],
}

impl tremola_tts_params {
    fn defaults() -> Self {
        Self {
            struct_size: size_of::<Self>() as u32,
            voice: ptr::null(),
            dict_path: ptr::null(),
            timbre: -1,
            speed: -1,
            rate: 0.0,
            pitch: -1,
            volume: -1,
            engine: ptr::null(),
            chunk_samples: 0,
            flags: 0,
            reserved: [0; 4],
        }
    }
}

pub struct tremola_tts_engine {
    pack: Arc<Pack>,
    pack_id: CString,
    pack_name: CString,
    pack_version: CString,
}

pub struct tremola_tts_stream {
    pack: Arc<Pack>,
    opts: SynthOptions,
    cancel: Arc<AtomicBool>,
    busy: AtomicBool,
}

pub type tremola_tts_pcm_callback = Option<
    unsafe extern "C" fn(
        samples: *const i16,
        sample_count: usize,
        sample_rate: u32,
        userdata: *mut c_void,
    ) -> c_int,
>;

fn cstr_opt(ptr: *const c_char, name: &str) -> Result<Option<String>, c_int> {
    if ptr.is_null() {
        return Ok(None);
    }
    match unsafe { CStr::from_ptr(ptr) }.to_str() {
        Ok(s) if s.is_empty() => Ok(None),
        Ok(s) => Ok(Some(s.to_string())),
        Err(_) => {
            set_error(&format!("{name} is not valid UTF-8"));
            Err(TREMOLA_TTS_ERR_INVALID)
        }
    }
}

fn parse_params(params: *const tremola_tts_params) -> Result<SynthOptions, c_int> {
    let mut p = tremola_tts_params::defaults();
    if !params.is_null() {
        let caller_size = unsafe { (*params).struct_size };
        if caller_size < TREMOLA_TTS_PARAMS_MIN_SIZE {
            set_error(&format!(
                "tremola_tts_params.struct_size {} is smaller than minimum {} (call tremola_tts_params_init)",
                caller_size, TREMOLA_TTS_PARAMS_MIN_SIZE));
            return Err(TREMOLA_TTS_ERR_INVALID);
        }
        let copy_len = (caller_size as usize).min(size_of::<tremola_tts_params>());
        let dst = &mut p as *mut tremola_tts_params as *mut u8;
        let src = params as *const u8;
        unsafe {
            ptr::copy_nonoverlapping(src, dst, copy_len);
        }
        // Restore defaults for fields not fully present in a smaller prefix.
        let covered = |off: usize, len: usize| (caller_size as usize) >= off + len;
        let def = tremola_tts_params::defaults();
        if !covered(std::mem::offset_of!(tremola_tts_params, timbre), 4) {
            p.timbre = def.timbre;
        }
        if !covered(std::mem::offset_of!(tremola_tts_params, speed), 4) {
            p.speed = def.speed;
        }
        if !covered(std::mem::offset_of!(tremola_tts_params, rate), 4) {
            p.rate = def.rate;
        }
        if !covered(std::mem::offset_of!(tremola_tts_params, pitch), 4) {
            p.pitch = def.pitch;
        }
        if !covered(std::mem::offset_of!(tremola_tts_params, volume), 4) {
            p.volume = def.volume;
        }
        if !covered(
            std::mem::offset_of!(tremola_tts_params, engine),
            size_of::<*const c_char>(),
        ) {
            p.engine = def.engine;
        }
        if !covered(std::mem::offset_of!(tremola_tts_params, chunk_samples), 4) {
            p.chunk_samples = def.chunk_samples;
        }
        if !covered(std::mem::offset_of!(tremola_tts_params, flags), 4) {
            p.flags = def.flags;
        }
        if !covered(std::mem::offset_of!(tremola_tts_params, reserved), 16) {
            p.reserved = def.reserved;
        }
    }
    if p.flags != 0 || p.reserved != [0; 4] {
        set_error("tremola_tts_params.flags and reserved must be zero");
        return Err(TREMOLA_TTS_ERR_INVALID);
    }
    let voice = cstr_opt(p.voice, "voice")?;
    let dict = cstr_opt(p.dict_path, "dict_path")?;
    let engine_s = cstr_opt(p.engine, "engine")?;
    let engine = match engine_s.as_deref().map(|s| s.to_lowercase()) {
        None => EngineChoice::Auto,
        Some(ref s) if s == "auto" => EngineChoice::Auto,
        Some(ref s) if s == "allophon" || s == "allophone" || s == "psola" => {
            EngineChoice::Allophon
        }
        Some(ref s) if s == "builtin" || s == "waveform" || s == "bank" => EngineChoice::Builtin,
        Some(s) => {
            set_error(&format!(
                "unknown engine '{s}' (use auto, allophon or builtin)"
            ));
            return Err(TREMOLA_TTS_ERR_INVALID);
        }
    };
    let volume = if p.volume < 0 {
        0.8
    } else {
        p.volume.clamp(0, 100) as f32 / 100.0
    };
    let rate = if p.rate.is_finite() && p.rate > 0.0 {
        p.rate.clamp(0.25, 4.0)
    } else {
        0.0
    };
    let chunk = if p.chunk_samples == 0 {
        1024
    } else {
        p.chunk_samples.clamp(64, 65536) as usize
    };
    let user_stress = if let Some(d) = &dict {
        let map = load_user_stress(Path::new(d)).map_err(|e| {
            set_error(&format!("dictionary: {e}"));
            TREMOLA_TTS_ERR_IO
        })?;
        Some(Arc::new(map))
    } else {
        None
    };
    Ok(SynthOptions {
        voice,
        timbre: if p.timbre < 0 {
            -1
        } else {
            p.timbre.clamp(0, 9)
        },
        speed: if p.speed < 0 { -1 } else { p.speed.clamp(0, 9) },
        rate,
        tuning: 1000,
        pitch: if p.pitch < 0 {
            -1
        } else {
            p.pitch.clamp(0, 100)
        },
        reverb: 0,
        noise: 0,
        volume,
        chunk_samples: chunk,
        engine,
        user_stress,
    })
}

fn open_engine(pack_dir: Option<&str>) -> Result<tremola_tts_engine, (c_int, String)> {
    let dir = resolve_pack_path(pack_dir.map(Path::new)).map_err(|e| (TREMOLA_TTS_ERR_IO, e))?;
    let pack = Pack::load(&dir).map_err(|e| (TREMOLA_TTS_ERR_IO, e))?;
    let pack_id =
        CString::new(pack.pack.id.clone()).unwrap_or_else(|_| CString::new("full").unwrap());
    let pack_name =
        CString::new(pack.pack.name.clone()).unwrap_or_else(|_| CString::new("Tremola").unwrap());
    let pack_version = CString::new(env!("CARGO_PKG_VERSION")).unwrap();
    Ok(tremola_tts_engine {
        pack: Arc::new(pack),
        pack_id,
        pack_name,
        pack_version,
    })
}

fn json_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

fn voices_json(pack: &Pack) -> String {
    let mut s = String::from("[");
    for (i, v) in pack.voices().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let p = pack.preset_for_voice(v);
        let engine = p
            .map(|p| p.engine.clone())
            .or(v.engine.clone())
            .unwrap_or_default();
        let timbre = p
            .map(|p| p.allophon_timbre_override.unwrap_or(p.timbre))
            .or(v.timbre)
            .unwrap_or(-1);
        let speed = p.map(|p| p.speed).or(v.speed).unwrap_or(-1);
        s.push_str(&format!(
            "{{\"id\":\"{}\",\"name\":\"{}\",\"engine\":\"{}\",\"timbre\":{},\"speed\":{},\"default\":{},\"aliases\":[",
            json_escape(&v.id), json_escape(&v.name), json_escape(&engine),
            timbre, speed, v.default || v.id == pack.default_voice_id()));
        for (j, a) in v.aliases.iter().enumerate() {
            if j > 0 {
                s.push(',');
            }
            s.push('"');
            s.push_str(&json_escape(a));
            s.push('"');
        }
        s.push_str("]}");
    }
    s.push(']');
    s
}

#[no_mangle]
pub extern "C" fn tremola_tts_abi_version() -> c_uint {
    TREMOLA_TTS_ABI_VERSION
}

#[no_mangle]
pub extern "C" fn tremola_tts_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn tremola_tts_last_error() -> *const c_char {
    LAST_ERROR.with(|slot| slot.borrow().as_ptr())
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_params_init(params: *mut tremola_tts_params) {
    if params.is_null() {
        return;
    }
    let mut p = tremola_tts_params::defaults();
    p.chunk_samples = 1024;
    *params = p;
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_params_init_low_latency(params: *mut tremola_tts_params) {
    if params.is_null() {
        return;
    }
    let mut p = tremola_tts_params::defaults();
    p.chunk_samples = 256;
    *params = p;
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_engine_new(
    pack_dir: *const c_char,
    out_engine: *mut *mut tremola_tts_engine,
) -> c_int {
    guard_int(|| {
        clear_error();
        if out_engine.is_null() {
            set_error("out_engine is NULL");
            return TREMOLA_TTS_ERR_INVALID;
        }
        *out_engine = ptr::null_mut();
        let dir = match cstr_opt(pack_dir, "pack_dir") {
            Ok(v) => v,
            Err(c) => return c,
        };
        match open_engine(dir.as_deref()) {
            Ok(e) => {
                *out_engine = Box::into_raw(Box::new(e));
                TREMOLA_TTS_OK
            }
            Err((code, msg)) => {
                set_error(&msg);
                code
            }
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_engine_free(engine: *mut tremola_tts_engine) {
    if !engine.is_null() {
        drop(Box::from_raw(engine));
    }
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_engine_pack_id(
    engine: *const tremola_tts_engine,
) -> *const c_char {
    if engine.is_null() {
        return ptr::null();
    }
    (*engine).pack_id.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_engine_pack_name(
    engine: *const tremola_tts_engine,
) -> *const c_char {
    if engine.is_null() {
        return ptr::null();
    }
    (*engine).pack_name.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_engine_pack_version(
    engine: *const tremola_tts_engine,
) -> *const c_char {
    if engine.is_null() {
        return ptr::null();
    }
    (*engine).pack_version.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_engine_sample_rate(engine: *const tremola_tts_engine) -> u32 {
    if engine.is_null() {
        return 0;
    }
    let e = &*engine;
    e.pack.manifest.sample_rate
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_engine_voice_count(engine: *const tremola_tts_engine) -> u32 {
    if engine.is_null() {
        return 0;
    }
    let e = &*engine;
    e.pack.voices().len() as u32
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_list_voices(
    pack_dir: *const c_char,
    out_json: *mut *mut c_char,
) -> c_int {
    guard_int(|| {
        clear_error();
        if out_json.is_null() {
            set_error("out_json is NULL");
            return TREMOLA_TTS_ERR_INVALID;
        }
        *out_json = ptr::null_mut();
        let dir = match cstr_opt(pack_dir, "pack_dir") {
            Ok(v) => v,
            Err(c) => return c,
        };
        let path = match resolve_pack_path(dir.as_deref().map(Path::new)) {
            Ok(p) => p,
            Err(e) => {
                set_error(&e);
                return TREMOLA_TTS_ERR_IO;
            }
        };
        let pack = match Pack::load(&path) {
            Ok(p) => p,
            Err(e) => {
                set_error(&e);
                return TREMOLA_TTS_ERR_IO;
            }
        };
        let json = voices_json(&pack);
        match CString::new(json) {
            Ok(c) => {
                *out_json = c.into_raw();
                TREMOLA_TTS_OK
            }
            Err(_) => {
                set_error("voice JSON contained NUL");
                TREMOLA_TTS_ERR_SYNTH
            }
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_stream_new(
    engine: *const tremola_tts_engine,
    params: *const tremola_tts_params,
    out_stream: *mut *mut tremola_tts_stream,
) -> c_int {
    guard_int(|| {
        clear_error();
        if engine.is_null() || out_stream.is_null() {
            set_error("engine and out_stream must be non-NULL");
            return TREMOLA_TTS_ERR_INVALID;
        }
        *out_stream = ptr::null_mut();
        let opts = match parse_params(params) {
            Ok(o) => o,
            Err(c) => return c,
        };
        // Validate the voice selection eagerly so bad ids fail here.
        if let Some(v) = &opts.voice {
            let p = &(*engine).pack;
            if p.find_voice(v).is_none()
                && p.engine
                    .as_ref()
                    .and_then(|e| crate::engine::find_preset(e, v))
                    .is_none()
            {
                let avail: Vec<&str> = p.voices().iter().map(|x| x.id.as_str()).collect();
                set_error(&format!(
                    "unknown voice '{v}' (available: {})",
                    avail.join(", ")
                ));
                return TREMOLA_TTS_ERR_INVALID;
            }
        }
        let st = tremola_tts_stream {
            pack: Arc::clone(&(*engine).pack),
            opts,
            cancel: Arc::new(AtomicBool::new(false)),
            busy: AtomicBool::new(false),
        };
        *out_stream = Box::into_raw(Box::new(st));
        TREMOLA_TTS_OK
    })
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_stream_free(stream: *mut tremola_tts_stream) {
    if !stream.is_null() {
        drop(Box::from_raw(stream));
    }
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_stream_cancel(stream: *mut tremola_tts_stream) {
    if !stream.is_null() {
        (*stream).cancel.store(true, Ordering::Relaxed);
    }
}

fn run_stream(
    st: &tremola_tts_stream,
    text: &str,
    callback: tremola_tts_pcm_callback,
    userdata: *mut c_void,
) -> c_int {
    let Some(cb) = callback else {
        set_error("callback is NULL");
        return TREMOLA_TTS_ERR_INVALID;
    };
    if st.busy.swap(true, Ordering::SeqCst) {
        set_error("stream is busy");
        return TREMOLA_TTS_ERR_BUSY;
    }
    st.cancel.store(false, Ordering::Relaxed);
    let sr = st.pack.manifest.sample_rate;
    let cancel = Arc::clone(&st.cancel);
    let result = st.pack.stream(text, &st.opts, &cancel, |chunk| {
        let rc = unsafe { cb(chunk.as_ptr(), chunk.len(), sr, userdata) };
        rc != 0
    });
    st.busy.store(false, Ordering::SeqCst);
    match result {
        Ok(StreamOutcome { cancelled, .. }) => {
            if cancelled {
                set_error("cancelled");
                TREMOLA_TTS_ERR_CANCELLED
            } else {
                clear_error();
                TREMOLA_TTS_OK
            }
        }
        Err(e) => map_error(e),
    }
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_stream_synthesize(
    stream: *mut tremola_tts_stream,
    text_utf8: *const c_char,
    callback: tremola_tts_pcm_callback,
    userdata: *mut c_void,
) -> c_int {
    guard_int(|| {
        clear_error();
        if stream.is_null() || text_utf8.is_null() {
            set_error("stream and text_utf8 must be non-NULL");
            return TREMOLA_TTS_ERR_INVALID;
        }
        let text = match CStr::from_ptr(text_utf8).to_str() {
            Ok(s) => s,
            Err(_) => {
                set_error("text_utf8 is not valid UTF-8");
                return TREMOLA_TTS_ERR_INVALID;
            }
        };
        run_stream(&*stream, text, callback, userdata)
    })
}

#[no_mangle]
pub unsafe extern "C" fn tremola_tts_synthesize(
    engine: *const tremola_tts_engine,
    text_utf8: *const c_char,
    params: *const tremola_tts_params,
    callback: tremola_tts_pcm_callback,
    userdata: *mut c_void,
) -> c_int {
    guard_int(|| {
        clear_error();
        let mut stream: *mut tremola_tts_stream = ptr::null_mut();
        let rc = tremola_tts_stream_new(engine, params, &mut stream);
        if rc != TREMOLA_TTS_OK {
            return rc;
        }
        let rc = tremola_tts_stream_synthesize(stream, text_utf8, callback, userdata);
        tremola_tts_stream_free(stream);
        rc
    })
}
