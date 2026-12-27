//! A CLAP plugin for Prism's tests: a stereo gain, `dev.prism.test-gain`.
//!
//! Parameters: Gain (dB, −60 to 24, default 0); Crash, which when on
//! aborts the process at the next block; Hang, which when on never
//! returns from the next block; and Smoothing (0 to 1, default 0). The
//! output is each input sample times `10^(gain / 20)`, computed in `f64`
//! and rounded to `f32` once. With smoothing `s` above 0 it then goes
//! through a one-pole low-pass per channel, `y += (1 − s) · (x − y)`,
//! whose memory `reset` clears: the plugin has state, as real ones do.

#![allow(unsafe_code, non_upper_case_globals)]

use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{
    CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE, clap_event_param_value, clap_input_events,
    clap_output_events,
};
use clap_sys::ext::audio_ports::{
    CLAP_AUDIO_PORT_IS_MAIN, CLAP_EXT_AUDIO_PORTS, CLAP_PORT_STEREO, clap_audio_port_info,
    clap_plugin_audio_ports,
};
use clap_sys::ext::params::{
    CLAP_EXT_PARAMS, CLAP_PARAM_IS_AUTOMATABLE, CLAP_PARAM_IS_STEPPED, clap_param_info,
    clap_plugin_params,
};
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::host::clap_host;
use clap_sys::id::{CLAP_INVALID_ID, clap_id};
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::process::{
    CLAP_PROCESS_CONTINUE, CLAP_PROCESS_ERROR, clap_process, clap_process_status,
};
use clap_sys::version::CLAP_VERSION;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};

const GAIN: clap_id = 0;
const CRASH: clap_id = 1;
const HANG: clap_id = 2;
const SMOOTHING: clap_id = 3;

/// The plugin's state, with CLAP's view of it first.
#[repr(C)]
struct Gain {
    plugin: clap_plugin,
    decibels: f64,
    crash: bool,
    hang: bool,
    smoothing: f64,
    /// The low-pass's last output, per channel.
    memory: [f32; 2],
}

/// The plugin's feature list, ending in NULL.
struct Features([*const c_char; 3]);

// SAFETY: pointers to string literals, never written.
unsafe impl Sync for Features {}

static FEATURES: Features = Features([c"audio-effect".as_ptr(), c"stereo".as_ptr(), null()]);

static DESCRIPTOR: clap_plugin_descriptor = clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: c"dev.prism.test-gain".as_ptr(),
    name: c"Prism Test Gain".as_ptr(),
    vendor: c"Prism".as_ptr(),
    url: c"".as_ptr(),
    manual_url: c"".as_ptr(),
    support_url: c"".as_ptr(),
    version: c"1.0.0".as_ptr(),
    description: c"A gain for Prism's plugin host tests".as_ptr(),
    features: (&raw const FEATURES.0).cast::<*const c_char>(),
};

static FACTORY: clap_plugin_factory = clap_plugin_factory {
    get_plugin_count: Some(plugin_count),
    get_plugin_descriptor: Some(plugin_descriptor),
    create_plugin: Some(create_plugin),
};

static PARAMS: clap_plugin_params = clap_plugin_params {
    count: Some(param_count),
    get_info: Some(param_info),
    get_value: Some(param_value),
    value_to_text: None,
    text_to_value: None,
    flush: Some(flush),
};

static PORTS: clap_plugin_audio_ports = clap_plugin_audio_ports {
    count: Some(port_count),
    get: Some(port_info),
};

/// The plugin file's entry point, which hosts look up by name.
#[unsafe(no_mangle)]
pub static clap_entry: clap_plugin_entry = clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(entry_init),
    deinit: Some(entry_deinit),
    get_factory: Some(get_factory),
};

unsafe extern "C" fn entry_init(_path: *const c_char) -> bool {
    true
}

unsafe extern "C" fn entry_deinit() {}

unsafe extern "C" fn get_factory(id: *const c_char) -> *const c_void {
    // SAFETY: the host passes a NUL-terminated id.
    if !id.is_null() && unsafe { CStr::from_ptr(id) } == CLAP_PLUGIN_FACTORY_ID {
        (&raw const FACTORY).cast()
    } else {
        null()
    }
}

unsafe extern "C" fn plugin_count(_factory: *const clap_plugin_factory) -> u32 {
    1
}

unsafe extern "C" fn plugin_descriptor(
    _factory: *const clap_plugin_factory,
    index: u32,
) -> *const clap_plugin_descriptor {
    if index == 0 {
        &raw const DESCRIPTOR
    } else {
        null()
    }
}

unsafe extern "C" fn create_plugin(
    _factory: *const clap_plugin_factory,
    _host: *const clap_host,
    id: *const c_char,
) -> *const clap_plugin {
    // SAFETY: the host passes a NUL-terminated id.
    if id.is_null() || unsafe { CStr::from_ptr(id) } != c"dev.prism.test-gain" {
        return null();
    }
    let gain = Box::into_raw(Box::new(Gain {
        plugin: clap_plugin {
            desc: &raw const DESCRIPTOR,
            plugin_data: null_mut(),
            init: Some(init),
            destroy: Some(destroy),
            activate: Some(activate),
            deactivate: Some(nothing),
            start_processing: Some(init),
            stop_processing: Some(nothing),
            reset: Some(reset),
            process: Some(process),
            get_extension: Some(get_extension),
            on_main_thread: Some(nothing),
        },
        decibels: 0.0,
        crash: false,
        hang: false,
        smoothing: 0.0,
        memory: [0.0; 2],
    }));
    // SAFETY: just made; `destroy` frees it.
    unsafe {
        (*gain).plugin.plugin_data = gain.cast();
        &raw const (*gain).plugin
    }
}

/// The state behind `plugin`.
///
/// # Safety
///
/// `plugin` is one `create_plugin` made and `destroy` has not freed.
unsafe fn state<'a>(plugin: *const clap_plugin) -> &'a mut Gain {
    // SAFETY: as the caller promises.
    unsafe { &mut *(*plugin).plugin_data.cast::<Gain>() }
}

unsafe extern "C" fn init(_plugin: *const clap_plugin) -> bool {
    true
}

unsafe extern "C" fn nothing(_plugin: *const clap_plugin) {}

unsafe extern "C" fn reset(plugin: *const clap_plugin) {
    // SAFETY: a live plugin.
    unsafe { state(plugin) }.memory = [0.0; 2];
}

unsafe extern "C" fn destroy(plugin: *const clap_plugin) {
    // SAFETY: made by `create_plugin` with `Box::into_raw`, freed once.
    drop(unsafe { Box::from_raw((*plugin).plugin_data.cast::<Gain>()) });
}

unsafe extern "C" fn activate(
    _plugin: *const clap_plugin,
    _sample_rate: f64,
    _min_frames: u32,
    _max_frames: u32,
) -> bool {
    true
}

unsafe extern "C" fn get_extension(
    _plugin: *const clap_plugin,
    id: *const c_char,
) -> *const c_void {
    if id.is_null() {
        return null();
    }
    // SAFETY: the host passes a NUL-terminated id.
    let id = unsafe { CStr::from_ptr(id) };
    if id == CLAP_EXT_PARAMS {
        (&raw const PARAMS).cast()
    } else if id == CLAP_EXT_AUDIO_PORTS {
        (&raw const PORTS).cast()
    } else {
        null()
    }
}

/// Applies the parameter changes in `events`.
///
/// # Safety
///
/// `gain` is live, and `events` is null or a host's valid event list.
unsafe fn apply(gain: &mut Gain, events: *const clap_input_events) {
    if events.is_null() {
        return;
    }
    // SAFETY: a valid list, as promised.
    let list = unsafe { &*events };
    let (Some(size), Some(get)) = (list.size, list.get) else {
        return;
    };
    // SAFETY: the list's own functions, given the list.
    for index in 0..unsafe { size(events) } {
        // SAFETY: an index below its size.
        let header = unsafe { get(events, index) };
        if header.is_null() {
            continue;
        }
        // SAFETY: not null, and valid through this call.
        let header_ref = unsafe { &*header };
        if header_ref.space_id != CLAP_CORE_EVENT_SPACE_ID
            || header_ref.type_ != CLAP_EVENT_PARAM_VALUE
        {
            continue;
        }
        // SAFETY: a parameter value event begins with this header; read
        // without assuming the host aligned it for its `f64`.
        let event = unsafe { header.cast::<clap_event_param_value>().read_unaligned() };
        match event.param_id {
            GAIN => gain.decibels = event.value.clamp(-60.0, 24.0),
            CRASH => gain.crash = event.value >= 0.5,
            HANG => gain.hang = event.value >= 0.5,
            SMOOTHING => gain.smoothing = event.value.clamp(0.0, 1.0),
            _ => {}
        }
    }
}

unsafe extern "C" fn process(
    plugin: *const clap_plugin,
    process: *const clap_process,
) -> clap_process_status {
    // SAFETY: a live plugin and the host's process call.
    let (gain, call) = unsafe { (state(plugin), &*process) };
    // SAFETY: the call's event list.
    unsafe { apply(gain, call.in_events) };
    if gain.crash {
        std::process::abort();
    }
    if gain.hang {
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    }
    if call.audio_inputs_count != 1 || call.audio_outputs_count != 1 {
        return CLAP_PROCESS_ERROR;
    }
    #[allow(clippy::cast_possible_truncation)]
    let factor = 10_f64.powf(gain.decibels / 20.0) as f32;
    // SAFETY: one input and one output buffer, as checked.
    let (input, output) = unsafe { (&*call.audio_inputs, &*call.audio_outputs) };
    let frames = call.frames_count as usize;
    for channel in 0..input.channel_count.min(output.channel_count) as usize {
        // SAFETY: each buffer has `channel_count` channels of `frames`
        // samples.
        let (from, to) = unsafe {
            (
                std::slice::from_raw_parts(*input.data32.add(channel), frames),
                std::slice::from_raw_parts_mut(*output.data32.add(channel), frames),
            )
        };
        #[allow(clippy::cast_possible_truncation)]
        let keep = gain.smoothing as f32;
        let memory = &mut gain.memory[channel.min(1)];
        for (out, sample) in to.iter_mut().zip(from) {
            *out = sample * factor;
            if keep > 0.0 {
                *memory += (1.0 - keep) * (*out - *memory);
                *out = *memory;
            }
        }
    }
    CLAP_PROCESS_CONTINUE
}

unsafe extern "C" fn param_count(_plugin: *const clap_plugin) -> u32 {
    4
}

unsafe extern "C" fn param_info(
    _plugin: *const clap_plugin,
    index: u32,
    info: *mut clap_param_info,
) -> bool {
    let (id, name, min, max, default, flags): (clap_id, &str, f64, f64, f64, u32) = match index {
        0 => (GAIN, "Gain", -60.0, 24.0, 0.0, CLAP_PARAM_IS_AUTOMATABLE),
        1 => (CRASH, "Crash", 0.0, 1.0, 0.0, CLAP_PARAM_IS_STEPPED),
        2 => (HANG, "Hang", 0.0, 1.0, 0.0, CLAP_PARAM_IS_STEPPED),
        3 => (
            SMOOTHING,
            "Smoothing",
            0.0,
            1.0,
            0.0,
            CLAP_PARAM_IS_AUTOMATABLE,
        ),
        _ => return false,
    };
    // SAFETY: the host gives room for one answer.
    let info = unsafe { &mut *info };
    info.id = id;
    info.flags = flags;
    info.cookie = null_mut();
    info.name = [0; clap_sys::string_sizes::CLAP_NAME_SIZE];
    for (slot, byte) in info.name.iter_mut().zip(name.bytes()) {
        *slot = byte.cast_signed();
    }
    info.module = [0; clap_sys::string_sizes::CLAP_PATH_SIZE];
    info.min_value = min;
    info.max_value = max;
    info.default_value = default;
    true
}

unsafe extern "C" fn param_value(plugin: *const clap_plugin, id: clap_id, value: *mut f64) -> bool {
    // SAFETY: a live plugin.
    let gain = unsafe { state(plugin) };
    let current = match id {
        GAIN => gain.decibels,
        CRASH => f64::from(u8::from(gain.crash)),
        HANG => f64::from(u8::from(gain.hang)),
        SMOOTHING => gain.smoothing,
        _ => return false,
    };
    // SAFETY: the host gives room for the value.
    unsafe { *value = current };
    true
}

unsafe extern "C" fn flush(
    plugin: *const clap_plugin,
    events: *const clap_input_events,
    _out: *const clap_output_events,
) {
    // SAFETY: a live plugin and the host's event list.
    unsafe { apply(state(plugin), events) };
}

unsafe extern "C" fn port_count(_plugin: *const clap_plugin, _input: bool) -> u32 {
    1
}

unsafe extern "C" fn port_info(
    _plugin: *const clap_plugin,
    index: u32,
    _input: bool,
    info: *mut clap_audio_port_info,
) -> bool {
    if index != 0 {
        return false;
    }
    // SAFETY: the host gives room for one answer.
    let info = unsafe { &mut *info };
    info.id = 0;
    info.name = [0; clap_sys::string_sizes::CLAP_NAME_SIZE];
    for (slot, byte) in info.name.iter_mut().zip(b"Main") {
        *slot = byte.cast_signed();
    }
    info.flags = CLAP_AUDIO_PORT_IS_MAIN;
    info.channel_count = 2;
    info.port_type = CLAP_PORT_STEREO.as_ptr();
    info.in_place_pair = CLAP_INVALID_ID;
    true
}
