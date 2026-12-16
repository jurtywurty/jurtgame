#![allow(non_upper_case_globals, non_snake_case)]

use super::{
    libx11::{self, Display, Window, _XPrivDisplay},
    xi_input,
};

pub const XIAllDevices: libc::c_int = 0 as libc::c_int;
pub const XI_RawMotion: libc::c_int = 17 as libc::c_int;
pub const XI_RawMotionMask: libc::c_int = (1 as libc::c_int) << XI_RawMotion;
pub const XI_TouchBegin: libc::c_int = 18;
pub const XI_TouchUpdate: libc::c_int = 19;
pub const XI_TouchEnd: libc::c_int = 20;
const XIAllMasterDevices: libc::c_int = 1;

/// The start of Xlib's `XIDeviceEvent`, as far as a touch needs it.
#[derive(Copy, Clone)]
#[repr(C)]
pub struct XIDeviceEvent {
    pub type_0: libc::c_int,
    pub serial: libc::c_ulong,
    pub send_event: libc::c_int,
    pub display: *mut Display,
    pub extension: libc::c_int,
    pub evtype: libc::c_int,
    pub time: Time,
    pub deviceid: libc::c_int,
    pub sourceid: libc::c_int,
    pub detail: libc::c_int,
    pub root: Window,
    pub event: Window,
    pub child: Window,
    pub root_x: f64,
    pub root_y: f64,
    pub event_x: f64,
    pub event_y: f64,
}

#[derive(Copy, Clone)]
#[repr(C)]
pub struct XIEventMask {
    pub deviceid: libc::c_int,
    pub mask_len: libc::c_int,
    pub mask: *mut libc::c_uchar,
}

#[derive(Copy, Clone)]
#[repr(C)]
pub struct XIValuatorState {
    pub mask_len: libc::c_int,
    pub mask: *mut libc::c_uchar,
    pub values: *mut libc::c_double,
}

pub type Time = libc::c_ulong;

#[derive(Copy, Clone)]
#[repr(C)]
pub struct XIRawEvent {
    pub type_0: libc::c_int,
    pub serial: libc::c_ulong,
    pub send_event: libc::c_int,
    pub display: *mut Display,
    pub extension: libc::c_int,
    pub evtype: libc::c_int,
    pub time: Time,
    pub deviceid: libc::c_int,
    pub sourceid: libc::c_int,
    pub detail: libc::c_int,
    pub flags: libc::c_int,
    pub valuators: XIValuatorState,
    pub raw_values: *mut libc::c_double,
}

use core::ffi::{c_char, c_int};
crate::declare_module!(
    LibXi,
    "libXi.so",
    "libXi.so.6",
    ...
    ...
    pub fn XQueryExtension(*mut Display, *const c_char, *mut c_int, *mut c_int, *mut c_int) -> c_int,
    pub fn XIQueryVersion(*mut Display, *mut c_int, *mut c_int) -> c_int,
    pub fn XISelectEvents(*mut Display, Window, *mut XIEventMask, c_int),
    pub fn XGetEventData(*mut Display, *mut libx11::XGenericEventCookie) -> c_int,
    pub fn XFreeEventData(*mut Display, *mut libx11::XGenericEventCookie),
    ...
    ...
    pub xi_extension_opcode: Option<i32>,
);

impl LibXi {
    pub unsafe fn query_xi_extension(
        &mut self,
        libx11: &mut libx11::LibX11,
        display: *mut Display,
    ) {
        let mut ev = 0;
        let mut err = 0;
        let mut xi_opcode = 0;

        if (libx11.XQueryExtension)(
            display,
            b"XInputExtension\x00" as *const u8 as *const libc::c_char,
            &mut xi_opcode,
            &mut ev,
            &mut err,
        ) == 0
        {
            return;
        }

        // check the version of XInput
        let mut major = 2;
        let mut minor = 3;
        if (self.XIQueryVersion)(display, &mut major, &mut minor) != 0 {
            return;
        }

        // select events to listen
        let mut mask = XI_RawMotionMask;
        let mut masks = XIEventMask {
            deviceid: XIAllDevices,
            mask_len: ::std::mem::size_of::<libc::c_int>() as _,
            mask: &mut mask as *mut _ as *mut _,
        };

        (self.XISelectEvents)(
            display,
            // this weird pointers is macro expansion of DefaultRootWindow(display)
            (*(*(display as _XPrivDisplay))
                .screens
                .offset((*(display as _XPrivDisplay)).default_screen as isize))
            .root,
            &mut masks,
            1 as libc::c_int,
        );
        self.xi_extension_opcode = Some(xi_opcode);
    }

    /// Asks for the window's touches. The server then sends them as touches instead of
    /// as a pretend mouse, one finger at a time.
    pub unsafe fn select_touch(&mut self, display: *mut Display, window: Window) {
        // Touch events need XInput 2.2. Asking again with the same version is allowed.
        let (mut major, mut minor) = (2, 3);
        if self.xi_extension_opcode.is_none()
            || (self.XIQueryVersion)(display, &mut major, &mut minor) != 0
            || (major, minor) < (2, 2)
        {
            return;
        }
        let mut mask = [0u8; 3];
        for event in [XI_TouchBegin, XI_TouchUpdate, XI_TouchEnd] {
            mask[event as usize / 8] |= 1 << (event % 8);
        }
        let mut masks = XIEventMask {
            deviceid: XIAllMasterDevices,
            mask_len: mask.len() as _,
            mask: mask.as_mut_ptr() as *mut _,
        };
        (self.XISelectEvents)(display, window, &mut masks, 1);
    }

    /// A touch event's finger and where it is in the window.
    pub unsafe fn read_touch(
        &mut self,
        xcookie: &mut libx11::XGenericEventCookie,
        display: *mut Display,
    ) -> Option<(u64, f32, f32)> {
        if (self.XGetEventData)(display, xcookie) == 0 {
            return None;
        }
        let e = std::ptr::read_unaligned(xcookie.data as *const XIDeviceEvent);
        (self.XFreeEventData)(display, &mut (*xcookie) as *mut _);
        Some((e.detail as u64, e.event_x as f32, e.event_y as f32))
    }

    /// Get mouse delta from XI_RawMotion's event XGenericEventCookie data
    pub unsafe fn read_cookie(
        &mut self,
        xcookie: &mut libx11::XGenericEventCookie,
        display: *mut Display,
    ) -> (f64, f64) {
        assert!(xcookie.evtype == xi_input::XI_RawMotion);

        (self.XGetEventData)(display, xcookie);

        let raw_event = xcookie.data as *mut xi_input::XIRawEvent;

        // Data returned from Xlib is not guaranteed to be aligned
        let ptr = (*raw_event).raw_values as *const f64;
        let dx = std::ptr::read_unaligned(ptr);
        let dy = std::ptr::read_unaligned(ptr.add(1));

        (self.XFreeEventData)(display, &mut (*xcookie) as *mut _);

        (dx, dy)
    }
}
