// roughly based on http://equalarea.com/paul/alsa-audio.html
//
// jurtgame: libasound is opened at run time (dlopen) instead of being linked, so the game
// still starts where ALSA is missing, and cross builds need no ALSA. If there is no
// libasound or no device can be opened, sounds are mixed into nothing at the real-time
// rate: the game runs silently instead of panicking.

use crate::PlaySoundParams;

use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void};

pub use crate::mixer::Playback;

mod consts {
    pub const DEVICES: &[&str] = &["default\0", "pipewire\0"];
    pub const RATE: u32 = 44100;
    pub const CHANNELS: u32 = 2;
    pub const PCM_BUFFER_SIZE: ::std::os::raw::c_ulong = 4096;
}

const SND_PCM_STREAM_PLAYBACK: c_int = 0;
const SND_PCM_ACCESS_RW_INTERLEAVED: c_int = 3;
const SND_PCM_FORMAT_FLOAT_LE: c_int = 14;

type Pcm = c_void;
type Params = c_void;

/// The few libasound functions used here.
struct Alsa {
    open: unsafe extern "C" fn(*mut *mut Pcm, *const c_char, c_int, c_int) -> c_int,
    hw_malloc: unsafe extern "C" fn(*mut *mut Params) -> c_int,
    hw_any: unsafe extern "C" fn(*mut Pcm, *mut Params) -> c_int,
    hw_access: unsafe extern "C" fn(*mut Pcm, *mut Params, c_int) -> c_int,
    hw_format: unsafe extern "C" fn(*mut Pcm, *mut Params, c_int) -> c_int,
    hw_buffer_size: unsafe extern "C" fn(*mut Pcm, *mut Params, c_ulong) -> c_int,
    hw_channels: unsafe extern "C" fn(*mut Pcm, *mut Params, c_uint) -> c_int,
    hw_rate_near: unsafe extern "C" fn(*mut Pcm, *mut Params, *mut c_uint, *mut c_int) -> c_int,
    hw_params: unsafe extern "C" fn(*mut Pcm, *mut Params) -> c_int,
    hw_free: unsafe extern "C" fn(*mut Params),
    sw_malloc: unsafe extern "C" fn(*mut *mut Params) -> c_int,
    sw_current: unsafe extern "C" fn(*mut Pcm, *mut Params) -> c_int,
    sw_start_threshold: unsafe extern "C" fn(*mut Pcm, *mut Params, c_ulong) -> c_int,
    sw_params: unsafe extern "C" fn(*mut Pcm, *mut Params) -> c_int,
    sw_free: unsafe extern "C" fn(*mut Params),
    prepare: unsafe extern "C" fn(*mut Pcm) -> c_int,
    wait: unsafe extern "C" fn(*mut Pcm, c_int) -> c_int,
    writei: unsafe extern "C" fn(*mut Pcm, *const c_void, c_ulong) -> c_long,
    recover: unsafe extern "C" fn(*mut Pcm, c_int, c_int) -> c_int,
}

unsafe fn load_alsa() -> Option<Alsa> {
    let lib = ["libasound.so.2\0", "libasound.so\0"]
        .iter()
        .map(|n| libc::dlopen(n.as_ptr() as _, libc::RTLD_NOW | libc::RTLD_LOCAL))
        .find(|l| !l.is_null())?;
    macro_rules! sym {
        ($name:expr) => {{
            let p = libc::dlsym(lib, concat!($name, "\0").as_ptr() as _);
            if p.is_null() {
                return None;
            }
            std::mem::transmute(p)
        }};
    }
    Some(Alsa {
        open: sym!("snd_pcm_open"),
        hw_malloc: sym!("snd_pcm_hw_params_malloc"),
        hw_any: sym!("snd_pcm_hw_params_any"),
        hw_access: sym!("snd_pcm_hw_params_set_access"),
        hw_format: sym!("snd_pcm_hw_params_set_format"),
        hw_buffer_size: sym!("snd_pcm_hw_params_set_buffer_size"),
        hw_channels: sym!("snd_pcm_hw_params_set_channels"),
        hw_rate_near: sym!("snd_pcm_hw_params_set_rate_near"),
        hw_params: sym!("snd_pcm_hw_params"),
        hw_free: sym!("snd_pcm_hw_params_free"),
        sw_malloc: sym!("snd_pcm_sw_params_malloc"),
        sw_current: sym!("snd_pcm_sw_params_current"),
        sw_start_threshold: sym!("snd_pcm_sw_params_set_start_threshold"),
        sw_params: sym!("snd_pcm_sw_params"),
        sw_free: sym!("snd_pcm_sw_params_free"),
        prepare: sym!("snd_pcm_prepare"),
        wait: sym!("snd_pcm_wait"),
        writei: sym!("snd_pcm_writei"),
        recover: sym!("snd_pcm_recover"),
    })
}

/// Opens and sets up the playback device; `None` (with a message) if anything fails.
unsafe fn setup_pcm_device(a: &Alsa) -> Option<*mut Pcm> {
    let mut pcm: *mut Pcm = std::ptr::null_mut();
    if !consts::DEVICES
        .iter()
        .any(|device| (a.open)(&mut pcm, device.as_ptr() as _, SND_PCM_STREAM_PLAYBACK, 0) >= 0)
    {
        eprintln!("sound: no ALSA playback device, playing silently");
        return None;
    }

    let mut hw: *mut Params = std::ptr::null_mut();
    if (a.hw_malloc)(&mut hw) < 0 {
        return None;
    }
    (a.hw_any)(pcm, hw);
    let mut rate = consts::RATE;
    let ok = (a.hw_access)(pcm, hw, SND_PCM_ACCESS_RW_INTERLEAVED) >= 0
        && (a.hw_format)(pcm, hw, SND_PCM_FORMAT_FLOAT_LE) >= 0
        && (a.hw_buffer_size)(pcm, hw, consts::PCM_BUFFER_SIZE) >= 0
        && (a.hw_channels)(pcm, hw, consts::CHANNELS) >= 0
        && (a.hw_rate_near)(pcm, hw, &mut rate, std::ptr::null_mut()) >= 0
        && (a.hw_params)(pcm, hw) >= 0;
    (a.hw_free)(hw);
    if !ok {
        eprintln!("sound: the ALSA device refused the format, playing silently");
        return None;
    }

    // Start as soon as data arrives.
    let mut sw: *mut Params = std::ptr::null_mut();
    if (a.sw_malloc)(&mut sw) < 0 {
        return None;
    }
    let ok = (a.sw_current)(pcm, sw) >= 0 && (a.sw_start_threshold)(pcm, sw, 0) >= 0 && (a.sw_params)(pcm, sw) >= 0;
    (a.sw_free)(sw);
    if !ok || (a.prepare)(pcm) < 0 {
        eprintln!("sound: could not start the ALSA device, playing silently");
        return None;
    }
    Some(pcm)
}

unsafe fn audio_thread(mut mixer: crate::mixer::Mixer) {
    let frames = consts::PCM_BUFFER_SIZE as usize;
    let mut buffer: Vec<f32> = vec![0.0; frames * 2];

    let alsa = load_alsa();
    if alsa.is_none() {
        eprintln!("sound: libasound not found, playing silently");
    }
    let device = alsa.as_ref().and_then(|a| setup_pcm_device(a).map(|p| (a, p)));

    let Some((a, pcm)) = device else {
        // No sound card: keep consuming sounds at the real rate so nothing piles up.
        let period = std::time::Duration::from_secs_f64(frames as f64 / consts::RATE as f64);
        loop {
            mixer.fill_audio_buffer(&mut buffer, frames);
            std::thread::sleep(period);
        }
    };

    loop {
        if (a.wait)(pcm, -1) < 0 {
            (a.recover)(pcm, -libc::EPIPE, 1);
        }
        mixer.fill_audio_buffer(&mut buffer, frames);
        let written = (a.writei)(pcm, buffer.as_ptr() as *const _, frames as _);
        if written < 0 {
            (a.recover)(pcm, written as _, 1);
        }
    }
}

pub struct AudioContext {
    pub(crate) mixer_ctrl: crate::mixer::MixerControl,
}

impl AudioContext {
    pub fn new() -> AudioContext {
        use crate::mixer::Mixer;

        let (mixer_builder, mixer_ctrl) = Mixer::new();
        std::thread::spawn(move || unsafe {
            audio_thread(mixer_builder.build());
        });

        AudioContext { mixer_ctrl }
    }
}

pub struct Sound {
    sound_id: u32,
}

impl Sound {
    pub fn load(ctx: &AudioContext, data: &[u8]) -> Sound {
        let sound_id = ctx.mixer_ctrl.load(data);

        Sound { sound_id }
    }

    pub fn play(&self, ctx: &AudioContext, params: PlaySoundParams) -> Playback {
        ctx.mixer_ctrl.play(self.sound_id, params)
    }

    pub fn stop(&self, ctx: &AudioContext) {
        ctx.mixer_ctrl.stop_all(self.sound_id);
    }

    pub fn set_volume(&self, ctx: &AudioContext, volume: f32) {
        ctx.mixer_ctrl.set_volume_all(self.sound_id, volume);
    }

    pub fn delete(&self, ctx: &AudioContext) {
        ctx.mixer_ctrl.delete(self.sound_id);
    }
}
