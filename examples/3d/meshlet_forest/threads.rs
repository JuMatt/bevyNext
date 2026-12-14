//! The threads the land, its forest and its light are made on, told to yield to the two that draw the picture: a
//! trial, off unless asked for.
//!
//! To the system all threads of a game are alike: six that plant, trace and bake, and the two a frame waits for.
//! On a Mac a thread can say what kind of work it does (its quality of service), and those of less urgency get
//! what is left. `BACKGROUND_THREADS=1`: "utility"; `2`: "background", the slow cores alone.
//!
//! Tried on 14 December 2026 on an M2 Pro. With 2 the fast flight in from the sea took 40.5 ms a frame in place
//! of 42.9, and chapter 5 some 39 in place of 41 to 46: the fast cores are left to the two, and their power to the
//! graphics. But the land's light maps, all there 9 seconds after the start, took 15 with 1 and over a minute with
//! 2. So it wants a way to see what comes late before it can stay on. The long frames while the sun runs
//! (100 to 160 ms) were the same with all three: they are not from waiting for a core.

#![allow(unsafe_code, reason = "a thread's quality of service is set by a call to the system")]

use std::sync::Arc;

/// What each of them is to do first.
pub fn in_the_background() -> Option<Arc<dyn Fn() + Send + Sync>> {
    #[cfg(target_os = "macos")]
    {
        let class = match crate::env_or("BACKGROUND_THREADS", 0u8) {
            0 => return None,
            1 => 0x11,
            _ => 0x09,
        };
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
        }
        Some(Arc::new(move || {
            // SAFETY: it takes two numbers and changes nothing but how the calling thread is scheduled.
            let failed = unsafe { pthread_set_qos_class_self_np(class, 0) };
            if failed != 0 {
                bevy::log::warn!("A background thread could not be told to yield ({failed}).");
            }
        }))
    }
    #[cfg(not(target_os = "macos"))]
    None
}
