//! macOS UI automation driver using built-in system frameworks and tools
//! (`CoreGraphics`, `osascript`, `pbcopy`, `screencapture`) with zero extra crates.

use super::GuiDriver;
use std::path::Path;

type Error = Box<dyn std::error::Error + Send + Sync>;

pub struct MacOsDriver;

impl MacOsDriver {
    pub fn new() -> Self {
        Self
    }
}

impl Default for MacOsDriver {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{Error, GuiDriver, MacOsDriver};
    use crate::gui_probe::capture_macos_screen;
    use std::{
        ffi::c_void,
        io::Write,
        path::Path,
        process::{Command, Stdio},
        ptr,
        thread::sleep,
        time::Duration,
    };

    const APP_ACTIVATE_SETTLE_MS: u64 = 450;
    const MOUSE_MOVE_SETTLE_MS: u64 = 40;
    const CLICK_HOLD_MS: u64 = 35;
    const POST_CLICK_SETTLE_MS: u64 = 120;
    const POST_PASTE_SETTLE_MS: u64 = 150;
    const SCROLL_SETTLE_MS: u64 = 500;

    // Apple CoreGraphics constants (CGEventTypes.h).
    const K_CG_HID_EVENT_TAP: u32 = 0;
    const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
    const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
    const K_CG_EVENT_MOUSE_MOVED: u32 = 5;
    const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;
    const K_CG_SCROLL_EVENT_UNIT_LINE: u32 = 1;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    type CGEventRef = *mut c_void;
    type CGEventSourceRef = *const c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayBounds(display: u32) -> CGRect;
        fn CGEventCreateMouseEvent(
            source: CGEventSourceRef,
            mouse_type: u32,
            mouse_cursor_position: CGPoint,
            mouse_button: u32,
        ) -> CGEventRef;
        // Non-variadic variant (macOS 10.13+), ABI-safe on both arm64 and x86_64.
        fn CGEventCreateScrollWheelEvent2(
            source: CGEventSourceRef,
            units: u32,
            wheel_count: u32,
            wheel1: i32,
            wheel2: i32,
            wheel3: i32,
        ) -> CGEventRef;
        fn CGEventPost(tap: u32, event: CGEventRef);
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    fn post_mouse_event(event_type: u32, [x, y]: [f64; 2]) -> Result<(), Error> {
        let point = CGPoint { x, y };
        // SAFETY: Passing a null event source requests the default HID event state;
        // we verify the returned event handle is non-null before posting and releasing.
        let event = unsafe {
            CGEventCreateMouseEvent(ptr::null(), event_type, point, K_CG_MOUSE_BUTTON_LEFT)
        };
        if event.is_null() {
            return Err(
                "macOS Maus-Event konnte nicht erzeugt werden (Bedienungshilfen-Berechtigung prüfen)"
                    .into(),
            );
        }
        unsafe {
            CGEventPost(K_CG_HID_EVENT_TAP, event);
            CFRelease(event.cast_const());
        }
        Ok(())
    }

    fn post_scroll_lines(lines: i32) -> Result<(), Error> {
        // SAFETY: Non-variadic CoreGraphics call with null source; non-null check before post/release.
        let event = unsafe {
            CGEventCreateScrollWheelEvent2(ptr::null(), K_CG_SCROLL_EVENT_UNIT_LINE, 1, lines, 0, 0)
        };
        if event.is_null() {
            return Err(
                "macOS Scroll-Event konnte nicht erzeugt werden (Bedienungshilfen-Berechtigung prüfen)"
                    .into(),
            );
        }
        unsafe {
            CGEventPost(K_CG_HID_EVENT_TAP, event);
            CFRelease(event.cast_const());
        }
        Ok(())
    }

    fn is_safe_app_name(name: &str) -> bool {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '.'))
    }

    impl GuiDriver for MacOsDriver {
        fn activate_app(&mut self, app_name: &str) -> Result<(), Error> {
            if !is_safe_app_name(app_name) {
                return Err(format!("Ungültiger Browser-/App-Name: {app_name}").into());
            }
            let script = format!("tell application \"{app_name}\" to activate");
            let status = Command::new("/usr/bin/osascript")
                .args(["-e", &script])
                .status()?;
            if !status.success() {
                return Err(format!("App '{app_name}' konnte nicht aktiviert werden").into());
            }
            sleep(Duration::from_millis(APP_ACTIVATE_SETTLE_MS));
            Ok(())
        }

        fn logical_screen_size(&self) -> Result<[f64; 2], Error> {
            // SAFETY: Pure read-only CoreGraphics display query.
            let bounds = unsafe { CGDisplayBounds(CGMainDisplayID()) };
            Ok([bounds.size.width, bounds.size.height])
        }

        fn capture_screen(&mut self, output: &Path) -> Result<(), Error> {
            capture_macos_screen(output, 0)
        }

        fn click(&mut self, logical_point: [f64; 2]) -> Result<(), Error> {
            post_mouse_event(K_CG_EVENT_MOUSE_MOVED, logical_point)?;
            sleep(Duration::from_millis(MOUSE_MOVE_SETTLE_MS));
            post_mouse_event(K_CG_EVENT_LEFT_MOUSE_DOWN, logical_point)?;
            sleep(Duration::from_millis(CLICK_HOLD_MS));
            post_mouse_event(K_CG_EVENT_LEFT_MOUSE_UP, logical_point)?;
            sleep(Duration::from_millis(POST_CLICK_SETTLE_MS));
            Ok(())
        }

        fn paste_text(&mut self, text: &str) -> Result<(), Error> {
            let mut child = Command::new("/usr/bin/pbcopy")
                .stdin(Stdio::piped())
                .spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(text.as_bytes())?;
            }
            if !child.wait()?.success() {
                return Err("pbcopy fehlgeschlagen".into());
            }
            let status = Command::new("/usr/bin/osascript")
                .args([
                    "-e",
                    "tell application \"System Events\" to keystroke \"a\" using command down",
                    "-e",
                    "delay 0.05",
                    "-e",
                    "tell application \"System Events\" to keystroke \"v\" using command down",
                ])
                .status()?;
            if !status.success() {
                return Err(
                    "Cmd+V fehlgeschlagen (Bedienungshilfen/Accessibility-Berechtigung prüfen)"
                        .into(),
                );
            }
            sleep(Duration::from_millis(POST_PASTE_SETTLE_MS));
            Ok(())
        }

        fn scroll_down(&mut self, at_logical_point: [f64; 2], lines: i32) -> Result<(), Error> {
            post_mouse_event(K_CG_EVENT_MOUSE_MOVED, at_logical_point)?;
            sleep(Duration::from_millis(MOUSE_MOVE_SETTLE_MS));
            // Negative wheel delta scrolls viewport downward in macOS browsers.
            post_scroll_lines(-lines.abs())?;
            sleep(Duration::from_millis(SCROLL_SETTLE_MS));
            Ok(())
        }
    }
}

#[cfg(not(target_os = "macos"))]
impl GuiDriver for MacOsDriver {
    fn activate_app(&mut self, _app_name: &str) -> Result<(), Error> {
        Err("gui-fill benötigt macOS (CoreGraphics / osascript)".into())
    }
    fn logical_screen_size(&self) -> Result<[f64; 2], Error> {
        Err("gui-fill benötigt macOS (CoreGraphics / osascript)".into())
    }
    fn capture_screen(&mut self, _output: &Path) -> Result<(), Error> {
        Err("gui-fill benötigt macOS (CoreGraphics / osascript)".into())
    }
    fn click(&mut self, _logical_point: [f64; 2]) -> Result<(), Error> {
        Err("gui-fill benötigt macOS (CoreGraphics / osascript)".into())
    }
    fn paste_text(&mut self, _text: &str) -> Result<(), Error> {
        Err("gui-fill benötigt macOS (CoreGraphics / osascript)".into())
    }
    fn scroll_down(&mut self, _at_logical_point: [f64; 2], _lines: i32) -> Result<(), Error> {
        Err("gui-fill benötigt macOS (CoreGraphics / osascript)".into())
    }
}
