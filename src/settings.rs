//! In-game settings, split into tabs, and the frame-rate limit.

use crate::controls::{Action, Binds, ACTIONS};
use crate::fx::Effects;
use crate::sky;
use crate::survival::Difficulty;
use crate::world::{WorldSize, WorldType};

#[derive(Clone, Copy, PartialEq)]
pub enum FpsLimit { Thirty, Sixty, Unlimited }

impl FpsLimit {
    /// Frames per second to hold to, or `None` for no cap.
    pub fn cap(self) -> Option<f64> {
        match self {
            FpsLimit::Thirty => Some(30.0),
            FpsLimit::Sixty => Some(60.0),
            FpsLimit::Unlimited => None,
        }
    }
}

/// Look sensitivity steps; 1.0 is the original speed.
const SENS_STEPS: [f32; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0];
const VOLUME_STEPS: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

/// When the on-screen touch controls show.
#[derive(Clone, Copy, PartialEq)]
pub enum TouchMode {
    /// Once the screen is touched, until the mouse or a key is used; always on phones.
    Auto,
    On,
    Off,
}

impl TouchMode {
    fn name(self) -> &'static str {
        match self {
            TouchMode::Auto => "AUTO",
            TouchMode::On => "ON",
            TouchMode::Off => "OFF",
        }
    }
}

/// Placing blocks when you are not pointing at one.
#[derive(Clone, Copy, PartialEq)]
pub enum Bridge {
    Off,
    /// Extend the block you stand on, or place against anything near the crosshair.
    On,
    /// Like `On`, but also floats a block three cells ahead when nothing is near.
    Free,
}

#[derive(Clone, Copy, PartialEq)]
pub enum DayLength { Fast, Normal, Slow, Paused }

impl DayLength {
    /// Real seconds for one full day, or `None` when time stands still.
    pub fn seconds(self) -> Option<f32> {
        match self {
            DayLength::Fast => Some(120.0),
            DayLength::Normal => Some(300.0),
            DayLength::Slow => Some(600.0),
            DayLength::Paused => None,
        }
    }
}

/// Field of view steps in degrees.
const FOV_STEPS: [f32; 7] = [50.0, 60.0, 70.0, 80.0, 90.0, 100.0, 110.0];

pub const TABS: [&str; 7] = ["GAME", "GRAPHICS", "DISPLAY", "CONTROLS", "DEBUG", "EXPERIMENTAL", "TOUCH"];
/// Index of the CONTROLS tab.
pub const CONTROLS_TAB: usize = 3;
/// Bindings shown on one page of the CONTROLS tab.
const BINDS_PER_PAGE: usize = 7;

#[derive(Clone)]
pub struct Settings {
    /// The difficulty and keep-inventory of the single-player world being played, shown
    /// in the GAME tab; `None` in menus and online. Saved with the world, not here.
    pub rules: Option<(Difficulty, bool)>,
    pub touch: TouchMode,
    /// Touch controls with the joystick on the right and the buttons on the left.
    pub left_handed: bool,
    /// Where the camera is: 0 the player's eyes, 1 behind them, 2 facing them. Not saved.
    pub camera: u8,
    pub open: bool,
    /// Index into `TABS`.
    pub tab: usize,
    pub fps: FpsLimit,
    /// Wait for the monitor's refresh before showing each frame.
    pub vsync: bool,
    /// Multiplies how fast the mouse (or a touch drag on Android) turns the camera.
    /// Sound effects volume, 0 (off) to 1.
    pub volume: f32,
    pub sens: f32,
    /// Vertical field of view in degrees.
    pub fov: f32,
    pub view: f32,
    /// Fraction of the screen resolution the 3D world is drawn at.
    pub scale: f32,
    /// Distant terrain fades into the sky instead of popping out.
    pub fog: bool,
    /// Every menu, button and piece of text cycles through the rainbow.
    pub rainbow: bool,
    pub bridge: Bridge,
    pub day: DayLength,
    /// Time of day, see `sky::at`. Saved with each world, not here.
    pub time: f32,
    /// Set by the "skip time" row, handled by the main loop.
    pub skip_time: bool,
    /// Text overlay with lots of numbers.
    pub debug: bool,
    pub graph: bool,
    /// Last choices on the new world screen.
    pub world_size: WorldSize,
    pub world_type: WorldType,
    /// Shader effects from the EXPERIMENTAL tab.
    pub fx: Effects,
    pub binds: Binds,
    /// Page of the CONTROLS tab.
    pub binds_page: usize,
    /// The action waiting for a key or mouse button to bind it to.
    pub capture: Option<Action>,
    /// Online play: the name others see and the last server joined.
    pub player_name: String,
    pub server_address: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            open: false,
            tab: 0,
            fps: FpsLimit::Sixty,
            vsync: true,
            sens: 1.0,
            volume: 1.0,
            fov: 70.0,
            view: 56.0,
            scale: 0.75,
            camera: 0,
            rules: None,
            touch: TouchMode::Auto,
            left_handed: false,
            fog: true,
            rainbow: false,
            bridge: Bridge::On,
            day: DayLength::Normal,
            time: 0.4,
            skip_time: false,
            debug: false,
            graph: false,
            world_size: WorldSize::Medium,
            world_type: WorldType::Inland,
            fx: Effects::default(),
            binds: Binds::default(),
            binds_page: 0,
            capture: None,
            player_name: String::new(),
            server_address: String::new(),
        }
    }
}

fn on(b: bool) -> &'static str {
    if b { "ON" } else { "OFF" }
}

/// The step after `v` in `steps`, wrapping round; unknown values go to the first step.
fn next_step(steps: &[f32], v: f32) -> f32 {
    match steps.iter().position(|s| (s - v).abs() < 0.01) {
        Some(i) => steps[(i + 1) % steps.len()],
        None => steps[0],
    }
}

const VIEWS: [f32; 3] = [32.0, 56.0, 96.0];
const SCALES: [f32; 3] = [0.5, 0.75, 1.0];

impl Settings {
    /// Button labels of the current tab. The last one always closes the menu.
    pub fn rows(&self) -> Vec<String> {
        match self.tab {
            0 => {
                let bridge = match self.bridge {
                    Bridge::Off => "OFF",
                    Bridge::On => "ON",
                    Bridge::Free => "FREE AIR",
                };
                let day = match self.day {
                    DayLength::Fast => "2 MIN",
                    DayLength::Normal => "5 MIN",
                    DayLength::Slow => "10 MIN",
                    DayLength::Paused => "PAUSED",
                };
                let look = if cfg!(target_os = "android") { "LOOK" } else { "MOUSE" };
                let mut rows = vec![
                    format!("BRIDGING: {bridge}"),
                    format!("DAY LENGTH: {day}"),
                    format!("TIME {} - TAP TO SKIP", sky::clock(self.time)),
                    format!("{look} SENSITIVITY: {}%", (self.sens * 100.0).round() as i32),
                    if self.volume <= 0.0 { "SOUND: OFF".into() } else { format!("SOUND: {}%", (self.volume * 100.0).round() as i32) },
                ];
                if let Some((difficulty, keep)) = self.rules {
                    rows.push(format!("DIFFICULTY: {}", difficulty.name()));
                    rows.push(format!("KEEP INVENTORY: {}", on(keep)));
                }
                rows.push("BACK".into());
                rows
            }
            1 => vec![
                format!("FOV: {}", self.fov as i32),
                format!("VIEW DISTANCE: {}", self.view as i32),
                format!("FOG: {}", on(self.fog)),
                format!("RAINBOW UI: {}", on(self.rainbow)),
                "BACK".into(),
            ],
            2 => {
                let fps = match self.fps {
                    FpsLimit::Thirty => "30",
                    FpsLimit::Sixty => "60",
                    FpsLimit::Unlimited => "UNLIMITED",
                };
                vec![
                    format!("CAMERA: {}", ["YOUR EYES", "BEHIND YOU", "FACING YOU"][self.camera as usize % 3]),
                    format!("FPS LIMIT: {fps}"),
                    format!("VSYNC: {}", on(self.vsync)),
                    format!("RESOLUTION: {}%", (self.scale * 100.0) as i32),
                    "BACK".into(),
                ]
            }
            CONTROLS_TAB => {
                let pages = ACTIONS.len().div_ceil(BINDS_PER_PAGE);
                let page = self.binds_page % pages;
                let mut v: Vec<String> = ACTIONS
                    .iter()
                    .skip(page * BINDS_PER_PAGE)
                    .take(BINDS_PER_PAGE)
                    .map(|a| {
                        let bind = if self.capture == Some(*a) { "PRESS A KEY OR BUTTON..." } else { self.binds.get(*a).label() };
                        format!("{}: {bind}", a.name())
                    })
                    .collect();
                v.push(format!("MORE ({}/{pages})", page + 1));
                v.push("RESET ALL".into());
                v.push("BACK".into());
                v
            }
            5 => {
                let fx = &self.fx;
                vec![
                    format!("SHADOWS: {}", ["OFF", "LOW", "HIGH"][fx.shadows.min(2) as usize]),
                    format!("SMOOTH LIGHTING: {}", on(fx.smooth)),
                    format!("WAVING LEAVES: {}", on(fx.waving)),
                    format!("FANCY SKY: {}", on(fx.sky)),
                    format!("CLOUDS: {}", on(fx.clouds)),
                    format!("GOD RAYS: {}", on(fx.rays)),
                    format!("BLOOM: {}", on(fx.bloom)),
                    format!("COLOUR GRADING: {}", on(fx.grade)),
                    "BACK".into(),
                ]
            }
            6 => vec![
                format!("TOUCH CONTROLS: {}", self.touch.name()),
                format!("LEFT-HANDED: {}", on(self.left_handed)),
                "BACK".into(),
            ],
            _ => vec![
                format!("DEBUG INFO: {}", on(self.debug)),
                format!("FRAME GRAPH: {}", on(self.graph)),
                "BACK".into(),
            ],
        }
    }

    /// Taps a row of the current tab. Returns true when the BACK row was tapped.
    pub fn tap(&mut self, row: usize) -> bool {
        let n = self.rows().len();
        self.capture = None;
        if row + 1 >= n {
            return true;
        }
        if self.tab == CONTROLS_TAB {
            let pages = ACTIONS.len().div_ceil(BINDS_PER_PAGE);
            let page = self.binds_page % pages;
            if row + 3 == n {
                self.binds_page = (page + 1) % pages;
            } else if row + 2 == n {
                self.binds = Binds::default();
            } else {
                // The next key or button pressed is bound; see `controls::any_pressed`.
                self.capture = ACTIONS.get(page * BINDS_PER_PAGE + row).copied();
            }
            return false;
        }
        match (self.tab, row) {
            (0, 0) => {
                self.bridge = match self.bridge {
                    Bridge::Off => Bridge::On,
                    Bridge::On => Bridge::Free,
                    Bridge::Free => Bridge::Off,
                }
            }
            (0, 1) => {
                self.day = match self.day {
                    DayLength::Fast => DayLength::Normal,
                    DayLength::Normal => DayLength::Slow,
                    DayLength::Slow => DayLength::Paused,
                    DayLength::Paused => DayLength::Fast,
                }
            }
            (0, 2) => self.skip_time = true,
            (0, 3) => self.sens = next_step(&SENS_STEPS, self.sens),
            (0, 4) => self.volume = next_step(&VOLUME_STEPS, self.volume),
            (0, 5) => self.rules = self.rules.map(|(d, keep)| (d.next(), keep)),
            (0, _) => self.rules = self.rules.map(|(d, keep)| (d, !keep)),
            (1, 0) => self.fov = next_step(&FOV_STEPS, self.fov),
            (1, 1) => self.view = next_step(&VIEWS, self.view),
            (1, 2) => self.fog = !self.fog,
            (1, _) => self.rainbow = !self.rainbow,
            (2, 0) => self.camera = (self.camera + 1) % 3,
            (2, 1) => {
                self.fps = match self.fps {
                    FpsLimit::Thirty => FpsLimit::Sixty,
                    FpsLimit::Sixty => FpsLimit::Unlimited,
                    FpsLimit::Unlimited => FpsLimit::Thirty,
                }
            }
            (2, 2) => self.vsync = !self.vsync,
            (2, _) => self.scale = next_step(&SCALES, self.scale),
            (5, 0) => self.fx.shadows = (self.fx.shadows + 1) % 3,
            (5, 1) => self.fx.smooth = !self.fx.smooth,
            (5, 2) => self.fx.waving = !self.fx.waving,
            (5, 3) => self.fx.sky = !self.fx.sky,
            (5, 4) => self.fx.clouds = !self.fx.clouds,
            (5, 5) => self.fx.rays = !self.fx.rays,
            (5, 6) => self.fx.bloom = !self.fx.bloom,
            (5, _) => self.fx.grade = !self.fx.grade,
            (6, 0) => {
                // Phones have nothing else to play with, so they cannot be left without.
                self.touch = match self.touch {
                    TouchMode::Auto => TouchMode::On,
                    TouchMode::On if !cfg!(target_os = "android") => TouchMode::Off,
                    _ => TouchMode::Auto,
                }
            }
            (6, _) => self.left_handed = !self.left_handed,
            (_, 0) => self.debug = !self.debug,
            _ => self.graph = !self.graph,
        }
        false
    }

    /// The settings kept between sessions, one `key=value` per line.
    pub fn to_text(&self) -> String {
        let fps = match self.fps {
            FpsLimit::Thirty => "30",
            FpsLimit::Sixty => "60",
            FpsLimit::Unlimited => "unlimited",
        };
        let bridge = match self.bridge {
            Bridge::Off => "off",
            Bridge::On => "on",
            Bridge::Free => "free",
        };
        let day = match self.day {
            DayLength::Fast => "fast",
            DayLength::Normal => "normal",
            DayLength::Slow => "slow",
            DayLength::Paused => "paused",
        };
        let b = |v: bool| if v { "1" } else { "0" };
        [
            format!("fps={fps}"),
            format!("vsync={}", b(self.vsync)),
            format!("sensitivity={}", self.sens),
            format!("volume={}", self.volume),
            format!("fov={}", self.fov),
            format!("view={}", self.view),
            format!("resolution={}", self.scale),
            format!("fog={}", b(self.fog)),
            format!("rainbow={}", b(self.rainbow)),
            format!("touch={}", self.touch.name().to_ascii_lowercase()),
            format!("lefthanded={}", b(self.left_handed)),
            format!("bridging={bridge}"),
            format!("day={day}"),
            format!("debug={}", b(self.debug)),
            format!("graph={}", b(self.graph)),
            format!("world_size={}", self.world_size.name().to_lowercase()),
            format!("world_type={}", self.world_type.name().to_lowercase()),
            format!("shadows={}", self.fx.shadows),
            format!("smooth_lighting={}", b(self.fx.smooth)),
            format!("waving_leaves={}", b(self.fx.waving)),
            format!("fancy_sky={}", b(self.fx.sky)),
            format!("clouds={}", b(self.fx.clouds)),
            format!("god_rays={}", b(self.fx.rays)),
            format!("bloom={}", b(self.fx.bloom)),
            format!("colour_grading={}", b(self.fx.grade)),
            format!("name={}", self.player_name),
            format!("server={}", self.server_address),
        ]
        .join("\n")
            + "\n"
            + &self.binds.to_text()
    }

    /// Settings read back from `to_text`. Unknown keys and bad values keep their defaults,
    /// so an old or hand-edited file never stops the game from starting.
    pub fn from_text(text: &str) -> Settings {
        let mut s = Settings::default();
        let pick = |steps: &[f32], v: &str, old: f32| {
            v.parse::<f32>().ok().and_then(|v| steps.iter().copied().find(|s| (s - v).abs() < 0.01)).unwrap_or(old)
        };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let (key, v) = (key.trim(), value.trim());
            if s.binds.read(key, v) {
                continue;
            }
            let flag = match v {
                "1" => Some(true),
                "0" => Some(false),
                _ => None,
            };
            match key {
                "fps" => {
                    s.fps = match v {
                        "30" => FpsLimit::Thirty,
                        "unlimited" => FpsLimit::Unlimited,
                        "60" => FpsLimit::Sixty,
                        _ => s.fps,
                    }
                }
                "vsync" => s.vsync = flag.unwrap_or(s.vsync),
                "sensitivity" => s.sens = pick(&SENS_STEPS, v, s.sens),
                "volume" => s.volume = pick(&VOLUME_STEPS, v, s.volume),
                "fov" => s.fov = pick(&FOV_STEPS, v, s.fov),
                "view" => s.view = pick(&VIEWS, v, s.view),
                "resolution" => s.scale = pick(&SCALES, v, s.scale),
                "fog" => s.fog = flag.unwrap_or(s.fog),
                "rainbow" => s.rainbow = flag.unwrap_or(s.rainbow),
                "touch" => {
                    s.touch = match v {
                        "on" => TouchMode::On,
                        "off" => TouchMode::Off,
                        _ => TouchMode::Auto,
                    }
                }
                "lefthanded" => s.left_handed = flag.unwrap_or(s.left_handed),
                "bridging" => {
                    s.bridge = match v {
                        "off" => Bridge::Off,
                        "free" => Bridge::Free,
                        "on" => Bridge::On,
                        _ => s.bridge,
                    }
                }
                "day" => {
                    s.day = match v {
                        "fast" => DayLength::Fast,
                        "slow" => DayLength::Slow,
                        "paused" => DayLength::Paused,
                        "normal" => DayLength::Normal,
                        _ => s.day,
                    }
                }
                "debug" => s.debug = flag.unwrap_or(s.debug),
                "graph" => s.graph = flag.unwrap_or(s.graph),
                "world_size" => {
                    s.world_size = WorldSize::ALL.into_iter().find(|w| w.name().eq_ignore_ascii_case(v)).unwrap_or(s.world_size)
                }
                "world_type" => {
                    s.world_type = WorldType::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(v)).unwrap_or(s.world_type)
                }
                "shadows" => s.fx.shadows = v.parse::<u8>().ok().filter(|q| *q <= 2).unwrap_or(s.fx.shadows),
                "smooth_lighting" => s.fx.smooth = flag.unwrap_or(s.fx.smooth),
                "waving_leaves" => s.fx.waving = flag.unwrap_or(s.fx.waving),
                "fancy_sky" => s.fx.sky = flag.unwrap_or(s.fx.sky),
                "clouds" => s.fx.clouds = flag.unwrap_or(s.fx.clouds),
                "god_rays" => s.fx.rays = flag.unwrap_or(s.fx.rays),
                "bloom" => s.fx.bloom = flag.unwrap_or(s.fx.bloom),
                "colour_grading" => s.fx.grade = flag.unwrap_or(s.fx.grade),
                "name" if crate::net::valid_name(v) => s.player_name = v.into(),
                "server" => s.server_address = v.chars().filter(|c| c.is_ascii_graphic()).take(64).collect(),
                _ => {}
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::Bind;

    #[test]
    fn every_tab_ends_with_back_and_every_other_row_changes_something() {
        for tab in 0..TABS.len() {
            let mut s = Settings { tab, ..Settings::default() };
            let rows = s.rows();
            assert!(rows.len() >= 3 && rows.len() <= 10, "tab {tab} does not fit the screen");
            assert!(s.tap(rows.len() - 1), "last row of tab {tab} must close");
            for row in 0..rows.len() - 1 {
                let mut s = Settings { tab, ..Settings::default() };
                let before = s.rows();
                assert!(!s.tap(row));
                // The skip-time row changes a flag, not its own label right away, and
                // RESET ALL changes nothing when nothing was changed.
                let reset = tab == CONTROLS_TAB && row + 2 == rows.len();
                assert!(s.rows() != before || s.skip_time || reset, "tab {tab} row {row} does nothing");
            }
        }
    }

    #[test]
    fn settings_survive_a_round_trip_through_text() {
        let mut s = Settings::default();
        s.fps = FpsLimit::Unlimited;
        s.vsync = false;
        s.sens = 1.5;
        s.fov = 100.0;
        s.view = 96.0;
        s.scale = 1.0;
        s.fog = false;
        s.rainbow = true;
        s.bridge = Bridge::Free;
        s.day = DayLength::Paused;
        s.fx = Effects { shadows: 2, smooth: true, waving: true, sky: true, clouds: true, rays: true, bloom: true, grade: true };
        s.debug = true;
        s.world_size = WorldSize::Large;
        s.world_type = WorldType::Floating;
        s.binds.set(Action::Jump, Bind::Mouse(macroquad::prelude::MouseButton::Right));
        let back = Settings::from_text(&s.to_text());
        assert_eq!(back.binds, s.binds);
        assert_eq!(back.to_text(), s.to_text());
        assert!(back.fps == FpsLimit::Unlimited && !back.vsync && back.sens == 1.5 && back.fov == 100.0);
        assert!(back.world_size == WorldSize::Large && back.world_type == WorldType::Floating);
        assert_eq!(back.fx, s.fx);
    }

    #[test]
    fn a_damaged_settings_file_falls_back_to_defaults() {
        let s = Settings::from_text("fov=12345\nsensitivity=abc\nnonsense\n=\nworld_size=huge\nvsync=maybe\nview=32\n");
        let d = Settings::default();
        assert_eq!((s.fov, s.sens, s.vsync, s.world_size), (d.fov, d.sens, d.vsync, d.world_size));
        assert_eq!(s.view, 32.0);
        assert_eq!(Settings::from_text("").to_text(), d.to_text());
    }
}


// Vsync. miniquad only sets the swap interval once, when the window opens (and never on
// Android), so these ask the platform's OpenGL layer directly. All of them must be called
// on the render thread, which is the thread the game loop runs on.

#[cfg(all(unix, not(target_os = "macos"), not(target_os = "ios")))]
mod dl {
    use std::ffi::{c_char, c_int, c_void, CStr};

    #[link(name = "dl")]
    extern "C" {
        fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    /// The library handle, or null. The game has already loaded these, so this is cheap.
    pub fn open(names: &[&CStr]) -> *mut c_void {
        for name in names {
            let lib = unsafe { dlopen(name.as_ptr(), 2) };
            if !lib.is_null() {
                return lib;
            }
        }
        std::ptr::null_mut()
    }

    pub fn sym(lib: *mut c_void, name: &CStr) -> *mut c_void {
        if lib.is_null() { lib } else { unsafe { dlsym(lib, name.as_ptr()) } }
    }

    /// EGL: used on Android, and on Linux when miniquad fell back from GLX.
    pub fn egl_swap_interval(interval: c_int) -> bool {
        let lib = open(&[c"libEGL.so.1", c"libEGL.so"]);
        let display = sym(lib, c"eglGetCurrentDisplay");
        let swap = sym(lib, c"eglSwapInterval");
        if display.is_null() || swap.is_null() {
            return false;
        }
        unsafe {
            let display: extern "C" fn() -> *mut c_void = std::mem::transmute(display);
            let swap: extern "C" fn(*mut c_void, c_int) -> u32 = std::mem::transmute(swap);
            let d = display();
            !d.is_null() && swap(d, interval) != 0
        }
    }
}

#[cfg(target_os = "android")]
pub fn set_vsync(on: bool) {
    dl::egl_swap_interval(on as i32);
}

/// Linux and BSD: miniquad draws through GLX, or EGL if GLX was unavailable.
#[cfg(all(unix, not(target_os = "android"), not(target_os = "macos"), not(target_os = "ios")))]
pub fn set_vsync(on: bool) {
    use std::ffi::{c_char, c_int, c_ulong, c_void};
    let interval = on as c_int;
    let gl = dl::open(&[c"libGLX.so.0", c"libGL.so.1", c"libGL.so"]);
    let current = dl::sym(gl, c"glXGetCurrentContext");
    let get_proc = dl::sym(gl, c"glXGetProcAddressARB");
    let display = dl::sym(gl, c"glXGetCurrentDisplay");
    let drawable = dl::sym(gl, c"glXGetCurrentDrawable");
    let query = dl::sym(gl, c"glXQueryExtensionsString");
    let x11 = dl::open(&[c"libX11.so.6", c"libX11.so"]);
    let screen = dl::sym(x11, c"XDefaultScreen");
    let glx_ready = [current, get_proc, display, drawable, query, screen].iter().all(|p| !p.is_null());
    unsafe {
        if glx_ready {
            let current: extern "C" fn() -> *mut c_void = std::mem::transmute(current);
            if !current().is_null() {
                let get_proc: extern "C" fn(*const c_char) -> *mut c_void = std::mem::transmute(get_proc);
                let display: extern "C" fn() -> *mut c_void = std::mem::transmute(display);
                let drawable: extern "C" fn() -> c_ulong = std::mem::transmute(drawable);
                let query: extern "C" fn(*mut c_void, c_int) -> *const c_char = std::mem::transmute(query);
                let screen: extern "C" fn(*mut c_void) -> c_int = std::mem::transmute(screen);
                let dpy = display();
                if dpy.is_null() {
                    return;
                }
                // Only call what the driver advertises: an unsupported call is an X error,
                // which would close the game.
                let ext = query(dpy, screen(dpy));
                let ext = if ext.is_null() { "" } else { std::ffi::CStr::from_ptr(ext).to_str().unwrap_or("") };
                let has = |name: &str| ext.split_whitespace().any(|e| e == name);
                if has("GLX_EXT_swap_control") {
                    let f = get_proc(c"glXSwapIntervalEXT".as_ptr());
                    if !f.is_null() {
                        let f: extern "C" fn(*mut c_void, c_ulong, c_int) = std::mem::transmute(f);
                        f(dpy, drawable(), interval);
                    }
                } else if has("GLX_MESA_swap_control") {
                    let f = get_proc(c"glXSwapIntervalMESA".as_ptr());
                    if !f.is_null() {
                        let f: extern "C" fn(u32) -> c_int = std::mem::transmute(f);
                        f(interval as u32);
                    }
                }
                return;
            }
        }
    }
    dl::egl_swap_interval(interval);
}

#[cfg(windows)]
pub fn set_vsync(on: bool) {
    use std::ffi::{c_char, c_void};
    #[link(name = "opengl32")]
    extern "system" {
        fn wglGetCurrentContext() -> *mut c_void;
        fn wglGetProcAddress(name: *const c_char) -> *mut c_void;
    }
    unsafe {
        if wglGetCurrentContext().is_null() {
            return;
        }
        let f = wglGetProcAddress(c"wglSwapIntervalEXT".as_ptr());
        // wglGetProcAddress can report failure as 1, 2, 3 or -1 instead of null.
        if matches!(f as isize, -1 | 0 | 1 | 2 | 3) {
            return;
        }
        let f: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
        f(on as i32);
    }
}

#[cfg(target_os = "macos")]
pub fn set_vsync(on: bool) {
    use std::ffi::{c_int, c_void};
    #[link(name = "OpenGL", kind = "framework")]
    extern "C" {
        fn CGLGetCurrentContext() -> *mut c_void;
        fn CGLSetParameter(ctx: *mut c_void, pname: c_int, params: *const c_int) -> c_int;
    }
    const SWAP_INTERVAL: c_int = 222; // kCGLCPSwapInterval
    unsafe {
        let ctx = CGLGetCurrentContext();
        if !ctx.is_null() {
            let value = on as c_int;
            CGLSetParameter(ctx, SWAP_INTERVAL, &value);
        }
    }
}

#[cfg(any(target_os = "ios", not(any(unix, windows))))]
pub fn set_vsync(_on: bool) {}
