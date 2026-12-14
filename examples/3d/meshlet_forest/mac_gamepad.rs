//! Gamepads through Apple's GameController framework (macOS), which supports the DualSense,
//! Xbox and MFi controllers natively. Bevy's own gamepad input (gilrs, through IOKit) often
//! leaves a DualSense unrecognised or unmapped on macOS.
#![allow(unsafe_code, reason = "GameController is reached through raw Objective-C messages")]

use objc2::{
    msg_send,
    runtime::{AnyClass, AnyObject, Bool},
};

#[link(name = "GameController", kind = "framework")]
unsafe extern "C" {}

/// One controller's state, sticks from -1 to 1 (y up), triggers from 0 to 1.
#[derive(Default, Clone, Copy, Debug)]
pub struct PadState {
    pub left: [f32; 2],
    pub right: [f32; 2],
    pub l2: f32,
    pub r2: f32,
    pub l1: bool,
    pub r1: bool,
    pub up: bool,
    pub down: bool,
    pub dpad_left: bool,
    pub dpad_right: bool,
    /// Cross on a DualSense (bottom face button).
    pub a: bool,
    /// Circle on a DualSense (right face button).
    pub b: bool,
    /// Options on a DualSense.
    pub menu: bool,
    /// Triangle on a DualSense (top face button).
    pub y: bool,
    /// Square on a DualSense (left face button).
    pub x: bool,
    /// The sticks pressed in.
    pub l3: bool,
    pub r3: bool,
}

fn value(element: *mut AnyObject) -> f32 {
    if element.is_null() {
        return 0.0;
    }
    // SAFETY: a GCControllerButtonInput or GCControllerAxisInput: both answer `value`
    unsafe { msg_send![&*element, value] }
}

fn pressed(button: *mut AnyObject) -> bool {
    if button.is_null() {
        return false;
    }
    // SAFETY: a GCControllerButtonInput
    let b: Bool = unsafe { msg_send![&*button, isPressed] };
    b.as_bool()
}

/// The first connected controller with an extended gamepad profile, if any.
pub fn poll() -> Option<(PadState, String)> {
    let class = AnyClass::get(c"GCController")?;
    // SAFETY: the messages are those of GCController, GCExtendedGamepad and their elements,
    // called on the main thread's run loop's state (they only read)
    unsafe {
        let list: *mut AnyObject = msg_send![class, controllers];
        if list.is_null() {
            return None;
        }
        let count: usize = msg_send![&*list, count];
        for i in 0..count {
            let controller: *mut AnyObject = msg_send![&*list, objectAtIndex: i];
            let pad: *mut AnyObject = msg_send![&*controller, extendedGamepad];
            if pad.is_null() {
                continue;
            }
            let stick = |name: &str| -> [f32; 2] {
                let s: *mut AnyObject = match name {
                    "left" => msg_send![&*pad, leftThumbstick],
                    _ => msg_send![&*pad, rightThumbstick],
                };
                if s.is_null() {
                    return [0.0; 2];
                }
                let x: *mut AnyObject = msg_send![&*s, xAxis];
                let y: *mut AnyObject = msg_send![&*s, yAxis];
                [value(x), value(y)]
            };
            let dpad: *mut AnyObject = msg_send![&*pad, dpad];
            let (up, down, left, right) = if dpad.is_null() {
                (false, false, false, false)
            } else {
                let u: *mut AnyObject = msg_send![&*dpad, up];
                let d: *mut AnyObject = msg_send![&*dpad, down];
                let l: *mut AnyObject = msg_send![&*dpad, left];
                let r: *mut AnyObject = msg_send![&*dpad, right];
                (pressed(u), pressed(d), pressed(l), pressed(r))
            };
            let button_a: *mut AnyObject = msg_send![&*pad, buttonA];
            let button_b: *mut AnyObject = msg_send![&*pad, buttonB];
            let button_menu: *mut AnyObject = msg_send![&*pad, buttonMenu];
            let button_y: *mut AnyObject = msg_send![&*pad, buttonY];
            let button_x: *mut AnyObject = msg_send![&*pad, buttonX];
            let l2: *mut AnyObject = msg_send![&*pad, leftTrigger];
            let r2: *mut AnyObject = msg_send![&*pad, rightTrigger];
            let l1: *mut AnyObject = msg_send![&*pad, leftShoulder];
            let r1: *mut AnyObject = msg_send![&*pad, rightShoulder];
            // (nil on a pad whose sticks have no button)
            let l3: *mut AnyObject = msg_send![&*pad, leftThumbstickButton];
            let r3: *mut AnyObject = msg_send![&*pad, rightThumbstickButton];
            let name: *mut AnyObject = msg_send![&*controller, vendorName];
            let name = if name.is_null() {
                "controller".to_string()
            } else {
                let utf8: *const std::ffi::c_char = msg_send![&*name, UTF8String];
                std::ffi::CStr::from_ptr(utf8).to_string_lossy().into_owned()
            };
            return Some((
                PadState {
                    left: stick("left"),
                    right: stick("right"),
                    l2: value(l2),
                    r2: value(r2),
                    l1: pressed(l1),
                    r1: pressed(r1),
                    up,
                    down,
                    dpad_left: left,
                    dpad_right: right,
                    a: pressed(button_a),
                    b: pressed(button_b),
                    menu: pressed(button_menu),
                    y: pressed(button_y),
                    x: pressed(button_x),
                    l3: pressed(l3),
                    r3: pressed(r3),
                },
                name,
            ));
        }
        None
    }
}
