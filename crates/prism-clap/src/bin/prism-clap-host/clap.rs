//! Loading a CLAP plugin and calling it: the only unsafe code in Prism.
//!
//! Every call into the plugin goes through a function pointer it handed
//! over, with arguments laid out as the CLAP headers say. A plugin that
//! breaks the standard can corrupt or crash this process, and only this
//! process: Prism runs one host process per plugin and bypasses any that
//! fails.

#![allow(unsafe_code)]

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{
    CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_VALUE, clap_event_header, clap_event_param_value,
    clap_input_events, clap_output_events,
};
use clap_sys::ext::audio_ports::{
    CLAP_AUDIO_PORT_IS_MAIN, CLAP_EXT_AUDIO_PORTS, clap_audio_port_info, clap_plugin_audio_ports,
};
use clap_sys::ext::params::{
    CLAP_EXT_PARAMS, CLAP_PARAM_IS_HIDDEN, CLAP_PARAM_IS_STEPPED, clap_param_info,
    clap_plugin_params,
};
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::host::clap_host;
use clap_sys::plugin::clap_plugin;
use clap_sys::process::{CLAP_PROCESS_ERROR, clap_process};
use clap_sys::version::{CLAP_VERSION, clap_version_is_compatible};
use prism_clap::protocol::{ParamInfo, PluginInfo};
use std::ffi::{CStr, CString, c_char, c_void};
use std::marker::PhantomData;
use std::path::Path;
use std::ptr::{null, null_mut};

/// A C string the plugin gave, as text (empty for none).
///
/// # Safety
///
/// `text` is null or points at a NUL-terminated string that outlives the
/// call.
unsafe fn text(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: not null, and the caller promises the string.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

unsafe extern "C" fn no_extension(_host: *const clap_host, _id: *const c_char) -> *const c_void {
    null()
}

unsafe extern "C" fn ignore_request(_host: *const clap_host) {}

unsafe extern "C" fn events_size(list: *const clap_input_events) -> u32 {
    // SAFETY: the list is the one `Instance::process` made, whose context
    // is its event list, and it is only read during that call.
    let events = unsafe { &*(*list).ctx.cast::<Vec<clap_event_param_value>>() };
    u32::try_from(events.len()).unwrap_or(0)
}

unsafe extern "C" fn events_get(
    list: *const clap_input_events,
    index: u32,
) -> *const clap_event_header {
    // SAFETY: as in `events_size`.
    let events = unsafe { &*(*list).ctx.cast::<Vec<clap_event_param_value>>() };
    usize::try_from(index)
        .ok()
        .and_then(|index| events.get(index))
        .map_or(null(), |event| &raw const event.header)
}

unsafe extern "C" fn drop_event(
    _list: *const clap_output_events,
    _event: *const clap_event_header,
) -> bool {
    true
}

/// A loaded CLAP file.
pub struct Library {
    entry: *const clap_plugin_entry,
    /// What plugins are told about their host; lives as long as they do.
    host: Box<clap_host>,
    // Dropped last, after `deinit`.
    _loaded: libloading::Library,
}

impl Library {
    /// Loads the plugin file or bundle at `path` and starts it.
    pub fn load(path: &Path) -> Result<Self, String> {
        let binary = prism_clap::scan::library_path(path);
        // SAFETY: loading runs the library's initialisers. Running the
        // plugin's code is what this process is for.
        let library = unsafe { libloading::Library::new(&binary) }
            .map_err(|error| format!("could not load {}: {error}", binary.display()))?;
        // SAFETY: a CLAP library exports `clap_entry`, a
        // `clap_plugin_entry`; the symbol's value is its address.
        let entry = unsafe { library.get::<*const clap_plugin_entry>(b"clap_entry\0") }
            .map(|symbol| *symbol)
            .map_err(|_| format!("{} is not a CLAP plugin", path.display()))?;
        if entry.is_null() {
            return Err(format!("{} is not a CLAP plugin", path.display()));
        }
        // SAFETY: not null, and it stays loaded with `library`.
        let entry_ref = unsafe { &*entry };
        if !clap_version_is_compatible(entry_ref.clap_version) {
            return Err(format!(
                "{} needs CLAP {}.{}",
                path.display(),
                entry_ref.clap_version.major,
                entry_ref.clap_version.minor
            ));
        }
        let init = entry_ref
            .init
            .ok_or_else(|| format!("{} has no init", path.display()))?;
        let plugin_path = CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| "the plugin's path has a NUL in it".to_owned())?;
        // SAFETY: called once, first, with the plugin's own path, as CLAP
        // asks.
        if !unsafe { init(plugin_path.as_ptr()) } {
            return Err(format!("{} would not start", path.display()));
        }
        let host = Box::new(clap_host {
            clap_version: CLAP_VERSION,
            host_data: null_mut(),
            name: c"Prism".as_ptr(),
            vendor: c"Prism".as_ptr(),
            url: c"https://github.com/Emmyhack/prism".as_ptr(),
            version: c"0.1".as_ptr(),
            get_extension: Some(no_extension),
            request_restart: Some(ignore_request),
            request_process: Some(ignore_request),
            request_callback: Some(ignore_request),
        });
        Ok(Self {
            entry,
            host,
            _loaded: library,
        })
    }

    fn entry(&self) -> &clap_plugin_entry {
        // SAFETY: checked when loaded; the library is still loaded.
        unsafe { &*self.entry }
    }

    fn factory(&self) -> Result<&clap_plugin_factory, String> {
        let get = self
            .entry()
            .get_factory
            .ok_or("the plugin has no factory")?;
        // SAFETY: the plugin's own function, given a factory id.
        let factory = unsafe { get(CLAP_PLUGIN_FACTORY_ID.as_ptr()) }.cast::<clap_plugin_factory>();
        if factory.is_null() {
            return Err("the plugin has no plugin factory".to_owned());
        }
        // SAFETY: not null; the plugin keeps its factory while loaded.
        Ok(unsafe { &*factory })
    }

    /// Every plugin the file offers, with its parameters.
    pub fn describe(&self) -> Result<Vec<PluginInfo>, String> {
        let factory = self.factory()?;
        let count = factory.get_plugin_count.ok_or("the factory cannot count")?;
        let describe = factory
            .get_plugin_descriptor
            .ok_or("the factory has no descriptors")?;
        // SAFETY: the factory's own function, given the factory.
        let count = unsafe { count(factory) };
        let mut plugins = Vec::new();
        for index in 0..count {
            // SAFETY: as above, with an index below the count.
            let descriptor = unsafe { describe(factory, index) };
            if descriptor.is_null() {
                continue;
            }
            // SAFETY: not null; descriptors live as long as the factory.
            let descriptor = unsafe { &*descriptor };
            let mut features = Vec::new();
            let mut feature = descriptor.features;
            // SAFETY: a NULL-terminated array of strings, when given.
            while !feature.is_null() && !unsafe { *feature }.is_null() {
                // SAFETY: an element of that array, before its end.
                features.push(unsafe { text(*feature) });
                // SAFETY: the array goes on until its NULL.
                feature = unsafe { feature.add(1) };
            }
            // SAFETY: the descriptor's strings live as it does.
            let id = unsafe { text(descriptor.id) };
            let params = Instance::create(self, &id)
                .map(|plugin| plugin.params())
                .unwrap_or_default();
            plugins.push(PluginInfo {
                // SAFETY: as for `id`.
                name: unsafe { text(descriptor.name) },
                // SAFETY: as for `id`.
                vendor: unsafe { text(descriptor.vendor) },
                // SAFETY: as for `id`.
                version: unsafe { text(descriptor.version) },
                id,
                features,
                params,
            });
        }
        Ok(plugins)
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        if let Some(deinit) = self.entry().deinit {
            // SAFETY: once, last, after every plugin is destroyed (they
            // borrow the library).
            unsafe { deinit() };
        }
    }
}

/// One plugin made from a loaded file.
pub struct Instance<'library> {
    plugin: *const clap_plugin,
    channels: usize,
    activated: bool,
    processing: bool,
    steady_time: i64,
    events: Vec<clap_event_param_value>,
    _library: PhantomData<&'library Library>,
}

impl<'library> Instance<'library> {
    /// Makes plugin `id` and initialises it.
    pub fn create(library: &'library Library, id: &str) -> Result<Self, String> {
        let factory = library.factory()?;
        let create = factory
            .create_plugin
            .ok_or("the factory cannot make plugins")?;
        let plugin_id = CString::new(id).map_err(|_| "the plugin id has a NUL in it".to_owned())?;
        // SAFETY: the factory's own function, given the factory, a host
        // that outlives the plugin, and an id.
        let plugin = unsafe { create(factory, &raw const *library.host, plugin_id.as_ptr()) };
        if plugin.is_null() {
            return Err(format!("the file has no plugin {id}"));
        }
        let instance = Self {
            plugin,
            channels: 0,
            activated: false,
            processing: false,
            steady_time: 0,
            events: Vec::new(),
            _library: PhantomData,
        };
        let init = instance.vtable().init.ok_or("the plugin has no init")?;
        // SAFETY: once, right after it is made.
        if !unsafe { init(plugin) } {
            return Err(format!("{id} would not start"));
        }
        Ok(instance)
    }

    fn vtable(&self) -> &clap_plugin {
        // SAFETY: not null, and alive until `destroy` in `drop`.
        unsafe { &*self.plugin }
    }

    /// The plugin's extension `id`, if it has it.
    fn extension<T>(&self, id: &CStr) -> Option<&T> {
        let get = self.vtable().get_extension?;
        // SAFETY: the plugin's own function, given itself and an id.
        let extension = unsafe { get(self.plugin, id.as_ptr()) }.cast::<T>();
        // SAFETY: for the ids used here, the extension is a `T` that lives
        // as long as the plugin.
        (!extension.is_null()).then(|| unsafe { &*extension })
    }

    /// The plugin's visible parameters.
    pub fn params(&self) -> Vec<ParamInfo> {
        let Some(params) = self.extension::<clap_plugin_params>(CLAP_EXT_PARAMS) else {
            return Vec::new();
        };
        let (Some(count), Some(get_info)) = (params.count, params.get_info) else {
            return Vec::new();
        };
        // SAFETY: the extension's own function, given the plugin.
        let count = unsafe { count(self.plugin) };
        let mut found = Vec::new();
        for index in 0..count {
            // SAFETY: plain data; the plugin fills it in.
            let mut info: clap_param_info = unsafe { std::mem::zeroed() };
            // SAFETY: an index below the count, and room for the answer.
            if !unsafe { get_info(self.plugin, index, &raw mut info) }
                || info.flags & CLAP_PARAM_IS_HIDDEN != 0
            {
                continue;
            }
            found.push(ParamInfo {
                id: info.id,
                // SAFETY: the plugin wrote a NUL-terminated name.
                name: unsafe { text(info.name.as_ptr()) },
                min: info.min_value,
                max: info.max_value,
                default: info.default_value,
                stepped: info.flags & CLAP_PARAM_IS_STEPPED != 0,
            });
        }
        found
    }

    /// The channel count of the plugin's main input or output port, when
    /// it says.
    fn main_port_channels(&self, input: bool) -> Option<u32> {
        let ports = self.extension::<clap_plugin_audio_ports>(CLAP_EXT_AUDIO_PORTS)?;
        let (count, get) = (ports.count?, ports.get?);
        // SAFETY: the extension's own function, given the plugin.
        let count = unsafe { count(self.plugin, input) };
        (0..count).find_map(|index| {
            // SAFETY: plain data; the plugin fills it in.
            let mut info: clap_audio_port_info = unsafe { std::mem::zeroed() };
            // SAFETY: an index below the count, and room for the answer.
            let found = unsafe { get(self.plugin, index, input, &raw mut info) };
            (found && (index == 0 || info.flags & CLAP_AUDIO_PORT_IS_MAIN != 0))
                .then_some(info.channel_count)
        })
    }

    /// Readies the plugin to process `channels` channels at `sample_rate`,
    /// at most `max_frames` frames at a time.
    pub fn activate(
        &mut self,
        sample_rate: f64,
        channels: u32,
        max_frames: u32,
    ) -> Result<(), String> {
        for input in [true, false] {
            if let Some(port) = self.main_port_channels(input)
                && port != channels
            {
                return Err(format!("the plugin takes {port} channels, not {channels}"));
            }
        }
        let activate = self.vtable().activate.ok_or("the plugin cannot activate")?;
        // SAFETY: on an initialised, inactive plugin.
        if !unsafe { activate(self.plugin, sample_rate, 1, max_frames) } {
            return Err("the plugin would not activate".to_owned());
        }
        self.activated = true;
        if let Some(start) = self.vtable().start_processing {
            // SAFETY: on an active plugin.
            if !unsafe { start(self.plugin) } {
                return Err("the plugin would not start processing".to_owned());
            }
        }
        self.processing = true;
        self.channels = usize::try_from(channels).map_err(|_| "too many channels".to_owned())?;
        Ok(())
    }

    /// Sets parameter `id` to `value` from the next block on.
    pub fn set_param(&mut self, id: u32, value: f64) {
        self.events.push(clap_event_param_value {
            header: clap_event_header {
                size: u32::try_from(std::mem::size_of::<clap_event_param_value>()).unwrap_or(0),
                time: 0,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_PARAM_VALUE,
                flags: 0,
            },
            param_id: id,
            cookie: null_mut(),
            note_id: -1,
            port_index: -1,
            channel: -1,
            key: -1,
            value,
        });
    }

    /// Clears the plugin's processing state; parameters stay as set, and
    /// the plugin's clock starts again.
    pub fn reset(&mut self) {
        if let Some(reset) = self.vtable().reset {
            // SAFETY: on an initialised plugin, from the thread that
            // processes.
            unsafe { reset(self.plugin) };
        }
        self.steady_time = 0;
    }

    /// Processes `frames` frames of planar audio and returns the plugin's
    /// output, planar.
    pub fn process(&mut self, planar: &[f32], frames: usize) -> Result<Vec<f32>, String> {
        if !self.processing || planar.len() != frames * self.channels {
            return Err("the plugin is not ready for this audio".to_owned());
        }
        let process = self.vtable().process.ok_or("the plugin cannot process")?;
        let mut inputs: Vec<Vec<f32>> = planar.chunks(frames.max(1)).map(<[f32]>::to_vec).collect();
        inputs.resize(self.channels, vec![0.0; frames]);
        let mut outputs = vec![vec![0.0_f32; frames]; self.channels];
        let mut input_pointers: Vec<*mut f32> = inputs.iter_mut().map(Vec::as_mut_ptr).collect();
        let mut output_pointers: Vec<*mut f32> = outputs.iter_mut().map(Vec::as_mut_ptr).collect();
        let channel_count = u32::try_from(self.channels).map_err(|_| "too many channels")?;
        let input = clap_audio_buffer {
            data32: input_pointers.as_mut_ptr(),
            data64: null_mut(),
            channel_count,
            latency: 0,
            constant_mask: 0,
        };
        let mut output = clap_audio_buffer {
            data32: output_pointers.as_mut_ptr(),
            ..input
        };
        let in_events = clap_input_events {
            ctx: (&raw const self.events).cast_mut().cast(),
            size: Some(events_size),
            get: Some(events_get),
        };
        let out_events = clap_output_events {
            ctx: null_mut(),
            try_push: Some(drop_event),
        };
        let call = clap_process {
            steady_time: self.steady_time,
            frames_count: u32::try_from(frames).map_err(|_| "block too long")?,
            transport: null(),
            audio_inputs: &raw const input,
            audio_outputs: &raw mut output,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: &raw const in_events,
            out_events: &raw const out_events,
        };
        // SAFETY: a processing plugin, given buffers of `frames` samples
        // per channel for the channel count it accepted, and event lists
        // that live through the call.
        let status = unsafe { process(self.plugin, &raw const call) };
        self.events.clear();
        self.steady_time += i64::try_from(frames).unwrap_or(0);
        if status == CLAP_PROCESS_ERROR {
            return Err("the plugin failed to process".to_owned());
        }
        Ok(outputs.concat())
    }
}

impl Drop for Instance<'_> {
    fn drop(&mut self) {
        let vtable = *self.vtable();
        if self.processing
            && let Some(stop) = vtable.stop_processing
        {
            // SAFETY: stops what `activate` started.
            unsafe { stop(self.plugin) };
        }
        if self.activated
            && let Some(deactivate) = vtable.deactivate
        {
            // SAFETY: on an active, stopped plugin.
            unsafe { deactivate(self.plugin) };
        }
        if let Some(destroy) = vtable.destroy {
            // SAFETY: last, once; the plugin is not used after.
            unsafe { destroy(self.plugin) };
        }
    }
}

/// Moves standard output out of the plugin's reach: replies go to the
/// returned file, and anything a plugin prints goes to standard error.
#[cfg(unix)]
pub fn claim_stdout() -> std::io::Result<std::fs::File> {
    use std::os::fd::FromRawFd as _;
    // SAFETY: duplicating this process's own standard output.
    let replies = unsafe { libc::dup(libc::STDOUT_FILENO) };
    if replies < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: points standard output at standard error; both are this
    // process's own descriptors.
    if unsafe { libc::dup2(libc::STDERR_FILENO, libc::STDOUT_FILENO) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: `replies` is a new descriptor nothing else owns.
    Ok(unsafe { std::fs::File::from_raw_fd(replies) })
}
