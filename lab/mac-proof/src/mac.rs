//! The macOS calls the scenario makes in-process: its grants, keys sent to
//! Venus, the window list, the backdrop and the displays' modes. Elsewhere
//! each call fails, and run and scenario refuse to run off Apple Silicon
//! before any step reaches one.

/// Running app identity for a PID as reported by AppKit.
pub struct AppIdentity {
    pub bundle_id: Option<String>,
    pub name: Option<String>,
    pub executable: Option<std::path::PathBuf>,
    pub peers: Vec<u32>,
    pub regular_dock_app: bool,
}

#[cfg(not(target_os = "macos"))]
pub use elsewhere::{
    Switched, activate, app_identity, ask, backdrop, displays, grants, in_mirror_set, is_active,
    is_hidden, mirror, modifiers, press, repeat, switch, virtual_display, windows,
};
#[cfg(target_os = "macos")]
pub use native::{
    Switched, activate, app_identity, ask, backdrop, displays, grants, in_mirror_set, is_active,
    is_hidden, mirror, modifiers, press, repeat, switch, virtual_display, windows,
};

#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "keyboard injection runs only on macOS")
)]
#[derive(Clone, Copy)]
pub struct Repeat {
    pub code: u16,
    pub flags: u64,
    pub count: u32,
    pub delay_ms: u64,
    pub interval_ms: u64,
}

/// Runs a finite autorepeat plan (`keyDown`, up to `count` autorepeats unless `cancel` flips,
/// then guaranteed `keyUp` even on mid-burst error) and returns `sent_repeats`.
#[cfg(any(target_os = "macos", test))]
pub fn drive_repeat(
    r: Repeat,
    cancel: &std::sync::atomic::AtomicBool,
    mut emit: impl FnMut(bool, bool) -> Result<(), String>,
    mut sleep_ms: impl FnMut(u64),
) -> Result<u32, String> {
    use std::sync::atomic::Ordering;
    emit(true, false)?;
    sleep_ms(r.delay_ms);
    let (mut sent, mut err) = (0, None);
    while sent < r.count && !cancel.load(Ordering::Relaxed) {
        if let Err(e) = emit(true, true) {
            err = Some(e);
            break;
        }
        sent += 1;
        sleep_ms(r.interval_ms);
    }
    let up = emit(false, false);
    match (err, up) {
        (Some(e), _) | (None, Err(e)) => Err(e),
        (None, Ok(())) => Ok(sent),
    }
}

pub const VIRTUAL_DISPLAY_NAME: &str = "mac-proof HiDPI";

pub struct Window {
    pub id: u32,
    pub bounds: [f64; 4],
}

#[cfg(target_os = "macos")]
mod native {
    use super::{AppIdentity, VIRTUAL_DISPLAY_NAME, Window};
    use crate::retina::{Display, Mode};
    use objc2::{
        MainThreadMarker, msg_send,
        rc::{Allocated, Retained},
        runtime::{AnyClass, AnyObject, Sel},
        sel,
    };
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy,
        NSBackingStoreType, NSColor, NSRunningApplication, NSScreen, NSWindow,
        NSWindowCollectionBehavior, NSWindowStyleMask, NSWorkspace,
    };
    use objc2_core_foundation::{
        CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFRunLoop, CFRunLoopRunResult,
        CFString, CFType, CGPoint, CGRect, CGSize,
    };
    use objc2_core_graphics::{
        CGBeginDisplayConfiguration, CGCancelDisplayConfiguration, CGCompleteDisplayConfiguration,
        CGConfigureDisplayMirrorOfDisplay, CGConfigureDisplayWithDisplayMode, CGConfigureOption,
        CGDirectDisplayID, CGDisplayBounds, CGDisplayCopyAllDisplayModes, CGDisplayCopyDisplayMode,
        CGDisplayIsBuiltin, CGDisplayIsInMirrorSet, CGDisplayIsMain, CGDisplayMirrorsDisplay,
        CGDisplayMode, CGError, CGEvent, CGEventField, CGEventFlags, CGEventSource,
        CGEventSourceStateID, CGEventTapLocation, CGEventType, CGGetActiveDisplayList,
        CGMainDisplayID, CGPreflightPostEventAccess, CGPreflightScreenCaptureAccess,
        CGRectMakeWithDictionaryRepresentation, CGWindowLevelForKey, CGWindowLevelKey,
        CGWindowListCopyWindowInfo, CGWindowListOption, kCGDisplayShowDuplicateLowResolutionModes,
        kCGNullDirectDisplay, kCGNullWindowID, kCGWindowBounds, kCGWindowLayer, kCGWindowNumber,
        kCGWindowOwnerPID,
    };
    use std::{
        ffi::{CStr, c_char, c_void},
        io::{self, BufRead, Write},
        path::PathBuf,
        ptr,
        sync::atomic::AtomicBool,
        thread,
        time::{Duration, Instant},
    };

    // SAFETY: libdispatch's C ABI, from <dispatch/queue.h> and <dispatch/object.h>:
    // `dispatch_queue_t dispatch_queue_create(const char *label, dispatch_queue_attr_t attr)`
    // and `void dispatch_release(dispatch_object_t object)`. In C, `dispatch_object_t` is a
    // transparent union of object pointers, passed as its first pointer member, so a single
    // pointer argument matches it; the queue type is a pointer too. The caller passes a
    // NUL-terminated label that outlives the call and a null attribute (a serial queue),
    // owns the returned queue, and releases that reference exactly once, after handing the
    // queue to the display descriptor's `setQueue:`.
    #[expect(unsafe_code, reason = "the virtual display uses libdispatch directly")]
    #[link(name = "System")]
    unsafe extern "C" {
        fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> *mut AnyObject;
        fn dispatch_release(object: *mut AnyObject);
    }

    fn virtual_class(name: &CStr, selectors: &[Sel]) -> Result<&'static AnyClass, String> {
        let class = AnyClass::get(name)
            .ok_or_else(|| format!("virtual display: no class {}", name.to_string_lossy()))?;
        if class.class_method(sel!(alloc)).is_none() {
            return Err(format!(
                "virtual display: {} has no +alloc",
                class.name().to_string_lossy()
            ));
        }
        for &selector in selectors.iter().chain(&[sel!(retain), sel!(release)]) {
            if class.instance_method(selector).is_none() {
                return Err(format!(
                    "virtual display: {} has no -{selector}",
                    class.name().to_string_lossy()
                ));
            }
        }
        Ok(class)
    }

    /// Keeps a HiDPI virtual display alive until stdin closes.
    pub fn virtual_display() -> Result<(), String> {
        let descriptor_class = virtual_class(
            c"CGVirtualDisplayDescriptor",
            &[
                sel!(init),
                sel!(setName:),
                sel!(setVendorID:),
                sel!(setProductID:),
                sel!(setSerialNum:),
                sel!(setMaxPixelsWide:),
                sel!(setMaxPixelsHigh:),
                sel!(setSizeInMillimeters:),
                sel!(setWhitePoint:),
                sel!(setRedPrimary:),
                sel!(setGreenPrimary:),
                sel!(setBluePrimary:),
                sel!(setQueue:),
            ],
        )?;
        let display_class = virtual_class(
            c"CGVirtualDisplay",
            &[
                sel!(initWithDescriptor:),
                sel!(applySettings:),
                sel!(displayID),
            ],
        )?;
        let settings_class = virtual_class(
            c"CGVirtualDisplaySettings",
            &[sel!(init), sel!(setHiDPI:), sel!(setModes:)],
        )?;
        let mode_class = virtual_class(
            c"CGVirtualDisplayMode",
            &[sel!(initWithWidth:height:refreshRate:)],
        )?;
        let serial_number = descriptor_class
            .instance_method(sel!(setSerialNumber:))
            .is_some();
        let rotation = settings_class.instance_method(sel!(setRotation:)).is_some();
        let array_class = AnyClass::get(c"NSArray").ok_or("virtual display: no class NSArray")?;
        if array_class.class_method(sel!(arrayWithObject:)).is_none() {
            return Err("virtual display: NSArray has no +arrayWithObject:".to_owned());
        }
        for selector in [sel!(retain), sel!(release)] {
            if array_class.instance_method(selector).is_none() {
                return Err(format!("virtual display: NSArray has no -{selector}"));
            }
        }
        let allocate = |class: &AnyClass| -> Result<Allocated<AnyObject>, String> {
            #[expect(unsafe_code, reason = "private virtual-display selectors")]
            // SAFETY: +alloc was checked before any message was sent.
            let object: Allocated<AnyObject> = unsafe { msg_send![class, alloc] };
            if Allocated::as_ptr(&object).is_null() {
                return Err(format!(
                    "virtual display: {} alloc returned nil",
                    class.name().to_string_lossy()
                ));
            }
            Ok(object)
        };
        // Every `msg_send!` below sends a selector that `virtual_class` checked above, with
        // the argument and return types of the CoreGraphics classes: dimensions, IDs and
        // hiDPI are unsigned int, geometry is CGSize/CGPoint by value, applySettings:
        // returns BOOL, and each init returns the object or nil.
        let object = allocate(descriptor_class)?;
        #[expect(unsafe_code, reason = "private virtual-display selectors")]
        // SAFETY: init on a freshly allocated descriptor, per the note above.
        let descriptor: Option<Retained<AnyObject>> = unsafe { msg_send![object, init] };
        let descriptor =
            descriptor.ok_or("virtual display: CGVirtualDisplayDescriptor init returned nil")?;
        let name = CFString::from_str(VIRTUAL_DISPLAY_NAME);
        let name: &AnyObject = name.as_ref();
        #[expect(unsafe_code, reason = "private virtual-display selectors")]
        // SAFETY: checked setters with the argument types in the note above.
        unsafe {
            let _: () = msg_send![&descriptor, setName: name];
            let _: () = msg_send![&descriptor, setVendorID: 0x454fu32];
            let _: () = msg_send![&descriptor, setProductID: 1u32];
            let _: () = msg_send![&descriptor, setSerialNum: 1u32];
        }
        if serial_number {
            #[expect(unsafe_code, reason = "private virtual-display selectors")]
            // SAFETY: setSerialNumber: was checked above and takes an unsigned int.
            let _: () = unsafe { msg_send![&descriptor, setSerialNumber: 1u32] };
        }
        #[expect(unsafe_code, reason = "private virtual-display selectors")]
        // SAFETY: checked setters with the argument types in the note above.
        unsafe {
            let _: () = msg_send![&descriptor, setMaxPixelsWide: 2048u32];
            let _: () = msg_send![&descriptor, setMaxPixelsHigh: 1536u32];
            let _: () = msg_send![&descriptor, setSizeInMillimeters: CGSize::new(25.4 * 2048.0 / 220.0, 25.4 * 1536.0 / 220.0)];
            let _: () = msg_send![&descriptor, setWhitePoint: CGPoint::new(0.3125, 0.3291)];
            let _: () = msg_send![&descriptor, setRedPrimary: CGPoint::new(0.6797, 0.3203)];
            let _: () = msg_send![&descriptor, setGreenPrimary: CGPoint::new(0.2559, 0.6983)];
            let _: () = msg_send![&descriptor, setBluePrimary: CGPoint::new(0.1494, 0.0557)];
        }
        #[expect(unsafe_code, reason = "serial queue uses libdispatch")]
        // SAFETY: a static NUL-terminated label and a null (serial) attribute, per the
        // extern block's note.
        let queue =
            unsafe { dispatch_queue_create(c"mac-proof.virtual-display".as_ptr(), ptr::null()) };
        if queue.is_null() {
            return Err("virtual display: dispatch_queue_create returned nil".to_owned());
        }
        #[expect(unsafe_code, reason = "native queue ownership transfer")]
        // SAFETY: `queue` is the live queue created above; the descriptor's checked
        // setQueue: takes it, then this function releases its own reference exactly once.
        unsafe {
            let _: () = msg_send![&descriptor, setQueue: queue];
            dispatch_release(queue);
        }
        let object = allocate(display_class)?;
        #[expect(unsafe_code, reason = "private virtual-display selectors")]
        // SAFETY: initWithDescriptor: on a freshly allocated display, with the configured
        // descriptor, per the note above.
        let display: Option<Retained<AnyObject>> =
            unsafe { msg_send![object, initWithDescriptor: &*descriptor] };
        let display =
            display.ok_or("virtual display: CGVirtualDisplay initWithDescriptor: returned nil")?;
        let object = allocate(settings_class)?;
        #[expect(unsafe_code, reason = "private virtual-display selectors")]
        // SAFETY: init on freshly allocated settings, per the note above.
        let settings: Option<Retained<AnyObject>> = unsafe { msg_send![object, init] };
        let settings =
            settings.ok_or("virtual display: CGVirtualDisplaySettings init returned nil")?;
        #[expect(unsafe_code, reason = "private virtual-display selectors")]
        // SAFETY: setHiDPI: was checked above and takes an unsigned int.
        let _: () = unsafe { msg_send![&settings, setHiDPI: 1u32] };
        if rotation {
            #[expect(unsafe_code, reason = "private virtual-display selectors")]
            // SAFETY: setRotation: was checked above and takes an unsigned int.
            let _: () = unsafe { msg_send![&settings, setRotation: 0u32] };
        }
        let object = allocate(mode_class)?;
        #[expect(unsafe_code, reason = "private virtual-display selectors")]
        // SAFETY: initWithWidth:height:refreshRate: on a freshly allocated mode, with two
        // unsigned ints and a double, per the note above.
        let mode: Option<Retained<AnyObject>> = unsafe {
            msg_send![object, initWithWidth: 2048u32, height: 1536u32, refreshRate: 60.0f64]
        };
        let mode = mode.ok_or(
            "virtual display: CGVirtualDisplayMode initWithWidth:height:refreshRate: returned nil",
        )?;
        #[expect(unsafe_code, reason = "private virtual-display selectors")]
        // SAFETY: NSArray's arrayWithObject: with the mode, per the note above.
        let modes: Retained<AnyObject> = unsafe { msg_send![array_class, arrayWithObject: &*mode] };
        #[expect(unsafe_code, reason = "private virtual-display selectors")]
        // SAFETY: the checked setModes: and applySettings:, per the note above.
        let applied: bool = unsafe {
            let _: () = msg_send![&settings, setModes: &*modes];
            msg_send![&display, applySettings: &*settings]
        };
        if !applied {
            return Err("virtual display: CGVirtualDisplay applySettings: returned NO".to_owned());
        }
        #[expect(unsafe_code, reason = "private virtual-display selectors")]
        // SAFETY: displayID was checked above and returns an unsigned int.
        let id: u32 = unsafe { msg_send![&display, displayID] };
        println!("display {id}");
        io::stdout()
            .flush()
            .map_err(|error| format!("virtual display stdout: {error}"))?;
        io::copy(&mut io::stdin().lock(), &mut io::sink())
            .map_err(|error| format!("virtual display stdin: {error}"))?;
        drop(display);
        Ok(())
    }

    /// Shows a solid backdrop below normal windows until stdin closes.
    pub fn backdrop(rgb: [u8; 3]) -> Result<(), String> {
        let mtm = MainThreadMarker::new().ok_or("backdrop needs the main thread")?;
        let app = NSApplication::sharedApplication(mtm);
        if !app.setActivationPolicy(NSApplicationActivationPolicy::Accessory) {
            return Err("backdrop cannot use the Accessory activation policy".to_owned());
        }
        let screen = NSScreen::screens(mtm)
            .firstObject()
            .ok_or("backdrop has no main display")?;
        #[expect(unsafe_code, reason = "native AppKit window fixture")]
        // SAFETY: AppKit runs on the main thread, with a valid screen frame
        // and the borderless, buffered window styles.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                mtm.alloc(),
                screen.frame(),
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        #[expect(unsafe_code, reason = "native AppKit window fixture")]
        // SAFETY: the retained window owns its release, including after close.
        unsafe {
            window.setReleasedWhenClosed(false)
        };
        window.setOpaque(true);
        window.setHasShadow(false);
        let [r, g, b] = rgb.map(|channel| f64::from(channel) / 255.0);
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0);
        window.setBackgroundColor(Some(&color));
        let level = CGWindowLevelForKey(CGWindowLevelKey::DesktopIconWindowLevelKey);
        window.setLevel(level as isize + 1);
        window.setIgnoresMouseEvents(true);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        window.orderFrontRegardless();
        println!("shown");
        io::stdout()
            .flush()
            .map_err(|error| format!("backdrop stdout: {error}"))?;
        thread::spawn(|| {
            let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
            std::process::exit(0);
        });
        app.run();
        Err("backdrop run loop ended".to_owned())
    }

    /// Whether this process may capture other windows (Screen Recording)
    /// and post key events (Accessibility), without asking.
    pub fn grants() -> Result<(bool, bool), String> {
        Ok((
            CGPreflightScreenCaptureAccess(),
            CGPreflightPostEventAccess(),
        ))
    }

    fn activate_pid(pid: u32) -> Result<i32, String> {
        let pid = i32::try_from(pid).map_err(|error| format!("pid {pid}: {error}"))?;
        let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
            .ok_or_else(|| format!("no application with pid {pid}"))?;
        #[expect(deprecated, reason = "proof runner cannot assume app focus")]
        if !app.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps) {
            return Err(format!(
                "the application with pid {pid} cannot be activated"
            ));
        }
        Ok(pid)
    }

    /// Brings process `pid` to the front.
    pub fn activate(pid: u32) -> Result<(), String> {
        activate_pid(pid)?;
        thread::sleep(Duration::from_millis(500));
        Ok(())
    }

    /// Asks app `pid`, as another app would, to quit (`kAEQuitApplication`) or else to hide.
    pub fn ask(pid: u32, quit: bool) -> Result<(), String> {
        let pid = i32::try_from(pid).map_err(|error| format!("pid {pid}: {error}"))?;
        let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
            .ok_or_else(|| format!("no application with pid {pid}"))?;
        let sent = if quit { app.terminate() } else { app.hide() };
        sent.then_some(()).ok_or(format!("app {pid} refused"))
    }

    /// App `pid` with fresh state. AppKit updates that state only as the main run loop turns, so
    /// this turns it briefly first, and so runs on the main thread only.
    fn running(pid: u32) -> Result<Retained<NSRunningApplication>, String> {
        MainThreadMarker::new().ok_or("app state needs the main thread")?;
        let mode = CFString::from_static_str("kCFRunLoopDefaultMode");
        CFRunLoop::run_in_mode(Some(&mode), 0.05, false);
        let pid = i32::try_from(pid).map_err(|error| format!("pid {pid}: {error}"))?;
        NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
            .ok_or_else(|| format!("no application with pid {pid}"))
    }

    /// Whether process `pid` is the active application.
    pub fn is_active(pid: u32) -> Result<bool, String> {
        running(pid).map(|app| app.isActive())
    }

    /// Whether process `pid` is a hidden application.
    pub fn is_hidden(pid: u32) -> Result<bool, String> {
        running(pid).map(|app| app.isHidden())
    }

    pub fn app_identity(pid: u32) -> Result<AppIdentity, String> {
        let app = running(pid)?;
        let bid = app.bundleIdentifier();
        let executable = app
            .executableURL()
            .and_then(|u| u.path())
            .map(|p| PathBuf::from(p.to_string()));
        let peers = bid.as_deref().map_or_else(Vec::new, |id| {
            let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(id);
            (0..apps.count())
                .filter_map(|i| u32::try_from(apps.objectAtIndex(i).processIdentifier()).ok())
                .collect()
        });
        Ok(AppIdentity {
            bundle_id: bid.map(|id| id.to_string()),
            name: app.localizedName().map(|name| name.to_string()),
            executable,
            peers,
            regular_dock_app: app.activationPolicy() == NSApplicationActivationPolicy::Regular,
        })
    }

    fn post_key(pid: i32, code: u16, flags: u64, down: bool) -> Result<(), String> {
        let event = CGEvent::new_keyboard_event(None, code, down)
            .ok_or_else(|| format!("no key event for key code {code}"))?;
        CGEvent::set_flags(Some(&event), CGEventFlags::from_bits_retain(flags));
        CGEvent::post_to_pid(pid, Some(&event));
        Ok(())
    }

    /// Brings process `pid` to the front, then posts it each key, as a
    /// virtual key code and modifier flags, pressed and released.
    pub fn press(pid: u32, keys: &[(u16, u64)]) -> Result<(), String> {
        let pid = activate_pid(pid)?;
        thread::sleep(Duration::from_millis(500));
        for &(code, flags) in keys {
            for down in [true, false] {
                post_key(pid, code, flags, down)?;
                thread::sleep(Duration::from_millis(50));
            }
        }
        thread::sleep(Duration::from_millis(500));
        Ok(())
    }

    /// Activates `pid`, waits for focus while servicing the main run loop, and posts a finite
    /// autorepeat burst via `HIDEventTap` while `pid` stays frontmost; stops on `cancel` or
    /// focus loss and always posts a final `keyUp`.
    pub fn repeat(pid: u32, r: super::Repeat, cancel: &AtomicBool) -> Result<u32, String> {
        let _mtm = MainThreadMarker::new().ok_or("hold-repeat needs the main thread")?;
        let raw_pid = activate_pid(pid)?;
        let mode = CFString::from_static_str("kCFRunLoopDefaultMode");
        let pump = |ms: u64| {
            let until = Instant::now() + Duration::from_millis(ms);
            while let Some(rem) = until.checked_duration_since(Instant::now())
                && !rem.is_zero()
            {
                let res = CFRunLoop::run_in_mode(Some(&mode), rem.as_secs_f64(), false);
                if res == CFRunLoopRunResult::Finished {
                    thread::sleep(rem);
                    break;
                }
            }
        };
        let is_active = || {
            CFRunLoop::run_in_mode(Some(&mode), 0.0, false);
            NSWorkspace::sharedWorkspace()
                .frontmostApplication()
                .is_some_and(|a| a.processIdentifier() == raw_pid && a.isActive())
        };
        let deadline = Instant::now() + Duration::from_secs(1);
        while !is_active() {
            if Instant::now() >= deadline {
                return Err(format!("pid {raw_pid} did not become active"));
            }
            pump(20);
        }
        let src = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .ok_or("no HID event source")?;
        let flags = CGEventFlags::from_bits_retain(r.flags) | CGEventFlags::MaskNonCoalesced;
        let rep_f = CGEventField::KeyboardEventAutorepeat;
        super::drive_repeat(
            r,
            cancel,
            |down, rep| {
                if down && !is_active() {
                    return Err("target lost focus during repeat burst".into());
                }
                let ev = CGEvent::new_keyboard_event(Some(&src), r.code, down)
                    .ok_or_else(|| format!("no key event for key code {}", r.code))?;
                if rep {
                    CGEvent::set_integer_value_field(Some(&ev), rep_f, 1);
                }
                CGEvent::set_flags(Some(&ev), flags);
                CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&ev));
                Ok(())
            },
            pump,
        )
    }

    /// Posts `pairs` alternating Shift / Ctrl `FlagsChanged` press+release pairs (`2 * pairs` events).
    /// When `step` is true, waits for one line on stdin before each event (exiting cleanly on EOF)
    /// and writes `"ok\n"` to stdout after posting.
    pub fn modifiers(pid: u32, pairs: u32, step: bool) -> Result<(), String> {
        let pid = activate_pid(pid)?;
        thread::sleep(Duration::from_millis(250));
        let (mut rd, mut wr, mut line) = (io::stdin().lock(), io::stdout().lock(), String::new());
        for pair in 0..pairs {
            let (code, mask) = [(56u16, 0x2_0000), (59, 0x4_0000)][(pair % 2) as usize];
            for (down, flags) in [(true, mask), (false, 0u64)] {
                if step {
                    line.clear();
                    if rd.read_line(&mut line).map_err(|e| format!("stdin: {e}"))? == 0 {
                        return Ok(());
                    }
                }
                let ev = CGEvent::new_keyboard_event(None, code, down).ok_or("no flagsChanged")?;
                CGEvent::set_type(Some(&ev), CGEventType::FlagsChanged);
                CGEvent::set_flags(Some(&ev), CGEventFlags::from_bits_retain(flags));
                CGEvent::post_to_pid(pid, Some(&ev));
                if step {
                    wr.write_all(b"ok\n")
                        .and_then(|()| wr.flush())
                        .map_err(|e| format!("stdout: {e}"))?;
                } else {
                    thread::sleep(Duration::from_millis(2));
                }
            }
        }
        Ok(())
    }

    /// The ID and bounds of each on-screen window of process `pid` in its normal
    /// layer, and the size of the main display, all dimensions in points.
    pub fn windows(pid: u32) -> Result<(Vec<Window>, [f64; 2]), String> {
        let list =
            CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, kCGNullWindowID)
                .ok_or("the window list is unavailable")?;
        #[expect(unsafe_code, reason = "CoreGraphics window-list FFI")]
        // SAFETY: the window list is an array of dictionaries keyed by
        // strings (CGWindow.h), and the keys are constant strings.
        let (list, owner, layer, bounds_key, number_key) = unsafe {
            (
                CFRetained::cast_unchecked::<CFArray<CFDictionary<CFString, CFType>>>(list),
                kCGWindowOwnerPID,
                kCGWindowLayer,
                kCGWindowBounds,
                kCGWindowNumber,
            )
        };
        let number = |window: &CFDictionary<CFString, CFType>, key: &CFString| {
            window
                .get(key)
                .and_then(|value| value.downcast::<CFNumber>().ok())
                .and_then(|number| number.as_i64())
        };
        let mut found = Vec::new();
        for window in list.iter() {
            if number(&window, owner) != Some(i64::from(pid)) || number(&window, layer) != Some(0) {
                continue;
            }
            let Some(id) = number(&window, number_key)
                .and_then(|number| u32::try_from(number).ok())
                .filter(|id| *id != 0)
            else {
                continue;
            };
            let Some(bounds) = window
                .get(bounds_key)
                .and_then(|value| value.downcast::<CFDictionary>().ok())
            else {
                continue;
            };
            let mut rect = CGRect::default();
            #[expect(unsafe_code, reason = "CoreGraphics window-list FFI")]
            // SAFETY: `bounds` is an untyped dictionary, as the call takes,
            // and `rect` is a CGRect for the call to fill.
            let filled =
                unsafe { CGRectMakeWithDictionaryRepresentation(Some(&bounds), &mut rect) };
            if filled {
                found.push(Window {
                    id,
                    bounds: [
                        rect.origin.x,
                        rect.origin.y,
                        rect.size.width,
                        rect.size.height,
                    ],
                });
            }
        }
        let display = CGDisplayBounds(CGMainDisplayID());
        Ok((found, [display.size.width, display.size.height]))
    }

    fn mode(mode: &CGDisplayMode) -> Mode {
        let mode = Some(mode);
        let size = |value: usize| u32::try_from(value).unwrap_or(u32::MAX);
        Mode {
            width: size(CGDisplayMode::width(mode)),
            height: size(CGDisplayMode::height(mode)),
            pixel_width: size(CGDisplayMode::pixel_width(mode)),
            pixel_height: size(CGDisplayMode::pixel_height(mode)),
            refresh: CGDisplayMode::refresh_rate(mode),
            desktop: CGDisplayMode::is_usable_for_desktop_gui(mode),
        }
    }

    /// Every mode of `display`, with the HiDPI ones that macOS lists only
    /// on request.
    fn modes(display: CGDirectDisplayID) -> Result<Vec<CFRetained<CGDisplayMode>>, String> {
        #[expect(unsafe_code, reason = "CoreGraphics display-mode FFI")]
        // SAFETY: the key is a constant string.
        let key: &CFString = unsafe { kCGDisplayShowDuplicateLowResolutionModes };
        let options =
            CFDictionary::<CFString, CFBoolean>::from_slices(&[key], &[CFBoolean::new(true)]);
        #[expect(unsafe_code, reason = "CoreGraphics display-mode FFI")]
        // SAFETY: the options map a string key to a boolean, as
        // CGDirectDisplay.h asks.
        let list = unsafe { CGDisplayCopyAllDisplayModes(display, Some(options.as_opaque())) };
        let list = list.ok_or_else(|| format!("display {display} lists no modes"))?;
        #[expect(unsafe_code, reason = "CoreGraphics display-mode FFI")]
        // SAFETY: the list holds display modes (CGDirectDisplay.h).
        let list = unsafe { CFRetained::cast_unchecked::<CFArray<CGDisplayMode>>(list) };
        Ok(list.iter().collect())
    }

    /// Each active display, its current mode and every mode it offers.
    pub fn displays() -> Result<Vec<Display>, String> {
        let mut ids = [0; 16];
        let mut count = 0;
        #[expect(unsafe_code, reason = "CoreGraphics display-list FFI")]
        // SAFETY: `ids` has room for the 16 displays asked for, and `count`
        // is there for the call to fill.
        let error = unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut count) };
        if error != CGError::Success {
            return Err(format!(
                "the display list is unavailable: CGError {}",
                error.0
            ));
        }
        ids.iter()
            .take(count as usize)
            .map(|&id| {
                let current = CGDisplayCopyDisplayMode(id)
                    .ok_or_else(|| format!("display {id} has no current mode"))?;
                Ok(Display {
                    id,
                    main: CGDisplayIsMain(id),
                    builtin: CGDisplayIsBuiltin(id),
                    current: mode(&current),
                    modes: modes(id)?.iter().map(|each| mode(each)).collect(),
                })
            })
            .collect()
    }

    /// Sets `display` to `mode` for as long as this process runs, so that
    /// macOS restores it when the process ends however it ends.
    fn configure(display: CGDirectDisplayID, mode: &CGDisplayMode) -> Result<(), String> {
        let failed = |call: &str, error: CGError| format!("{call}: CGError {}", error.0);
        let mut config = ptr::null_mut();
        #[expect(unsafe_code, reason = "CoreGraphics configuration FFI")]
        // SAFETY: `config` is there for the call to fill.
        let error = unsafe { CGBeginDisplayConfiguration(&mut config) };
        if error != CGError::Success {
            return Err(failed("CGBeginDisplayConfiguration", error));
        }
        #[expect(unsafe_code, reason = "CoreGraphics configuration FFI")]
        // SAFETY: `config` was filled by CGBeginDisplayConfiguration and is not yet
        // completed or cancelled.
        let error = unsafe { CGConfigureDisplayWithDisplayMode(config, display, Some(mode), None) };
        if error != CGError::Success {
            #[expect(unsafe_code, reason = "CoreGraphics configuration FFI")]
            // SAFETY: `config` is still open; cancelling ends it and it is not used again.
            unsafe {
                CGCancelDisplayConfiguration(config)
            };
            return Err(failed("CGConfigureDisplayWithDisplayMode", error));
        }
        #[expect(unsafe_code, reason = "CoreGraphics configuration FFI")]
        // SAFETY: `config` is still open; completing ends it and it is not used again.
        let error =
            unsafe { CGCompleteDisplayConfiguration(config, CGConfigureOption::ForAppOnly) };
        if error != CGError::Success {
            return Err(failed("CGCompleteDisplayConfiguration", error));
        }
        Ok(())
    }

    /// A display switched to another mode, which `restore` or dropping it
    /// switches back.
    pub struct Switched {
        display: CGDirectDisplayID,
        original: Option<CFRetained<CGDisplayMode>>,
    }

    impl Switched {
        pub fn restore(&mut self) -> Result<(), String> {
            if let Some(original) = &self.original {
                configure(self.display, original)?;
            }
            // Kept after a failure, so that dropping it tries again.
            self.original = None;
            Ok(())
        }
    }

    impl Drop for Switched {
        fn drop(&mut self) {
            let _ = self.restore();
        }
    }

    /// Switches `display` to its mode equal to `to`.
    pub fn switch(display: CGDirectDisplayID, to: Mode) -> Result<Switched, String> {
        let original = CGDisplayCopyDisplayMode(display)
            .ok_or_else(|| format!("display {display} has no current mode"))?;
        let target = modes(display)?
            .into_iter()
            .find(|each| mode(each) == to)
            .ok_or_else(|| format!("display {display} no longer offers {to}"))?;
        configure(display, &target)?;
        Ok(Switched {
            display,
            original: Some(original),
        })
    }

    /// Whether `display` already belongs to a mirror set that the step must leave alone.
    pub fn in_mirror_set(display: CGDirectDisplayID) -> Result<bool, String> {
        Ok(CGDisplayIsInMirrorSet(display)
            || CGDisplayMirrorsDisplay(display) != kCGNullDirectDisplay)
    }

    fn configure_mirror(
        main: CGDirectDisplayID,
        master: CGDirectDisplayID,
        mode: Option<&CGDisplayMode>,
    ) -> Result<(), String> {
        let failed = |call: &str, error: CGError| format!("{call}: CGError {}", error.0);
        let mut config = ptr::null_mut();
        #[expect(unsafe_code, reason = "CoreGraphics mirror FFI")]
        // SAFETY: `config` is there for the call to fill.
        let error = unsafe { CGBeginDisplayConfiguration(&mut config) };
        if error != CGError::Success {
            return Err(failed("CGBeginDisplayConfiguration", error));
        }
        if let Some(mode) = mode {
            #[expect(unsafe_code, reason = "CoreGraphics mirror FFI")]
            // SAFETY: `config` was filled by CGBeginDisplayConfiguration and is not yet
            // completed or cancelled. Only the virtual master's mode changes.
            let error =
                unsafe { CGConfigureDisplayWithDisplayMode(config, master, Some(mode), None) };
            if error != CGError::Success {
                #[expect(unsafe_code, reason = "CoreGraphics mirror FFI")]
                // SAFETY: `config` is still open; cancelling ends it and it is not used again.
                unsafe {
                    CGCancelDisplayConfiguration(config)
                };
                return Err(failed("CGConfigureDisplayWithDisplayMode", error));
            }
        }
        #[expect(unsafe_code, reason = "CoreGraphics mirror FFI")]
        // SAFETY: `config` is still open. Only the main display mirrors the virtual master.
        let error = unsafe { CGConfigureDisplayMirrorOfDisplay(config, main, master) };
        if error != CGError::Success {
            #[expect(unsafe_code, reason = "CoreGraphics mirror FFI")]
            // SAFETY: `config` is still open; cancelling ends it and it is not used again.
            unsafe {
                CGCancelDisplayConfiguration(config)
            };
            return Err(failed("CGConfigureDisplayMirrorOfDisplay", error));
        }
        #[expect(unsafe_code, reason = "CoreGraphics mirror FFI")]
        // SAFETY: `config` is still open; completing ends it and it is not used again.
        let error =
            unsafe { CGCompleteDisplayConfiguration(config, CGConfigureOption::ForAppOnly) };
        if error != CGError::Success {
            return Err(failed("CGCompleteDisplayConfiguration", error));
        }
        Ok(())
    }

    /// A main display mirrored to a virtual one, which `restore` or dropping it unmirrors.
    pub struct Mirrored {
        main: Option<CGDirectDisplayID>,
    }

    impl Mirrored {
        pub fn restore(&mut self) -> Result<(), String> {
            if let Some(main) = self.main {
                configure_mirror(main, kCGNullDirectDisplay, None)?;
            }
            // Kept after a failure, so that dropping it tries again.
            self.main = None;
            Ok(())
        }
    }

    impl Drop for Mirrored {
        fn drop(&mut self) {
            let _ = self.restore();
        }
    }

    /// Switches the virtual display to `to` and makes it the main display's mirror master.
    pub fn mirror(
        main: CGDirectDisplayID,
        display: CGDirectDisplayID,
        to: Mode,
    ) -> Result<Mirrored, String> {
        if in_mirror_set(main)? {
            return Err(format!(
                "main display {main} already belongs to a mirror set"
            ));
        }
        let target = modes(display)?
            .into_iter()
            .find(|each| mode(each) == to)
            .ok_or_else(|| format!("display {display} no longer offers {to}"))?;
        let mirrored = Mirrored { main: Some(main) };
        configure_mirror(main, display, Some(&target))?;
        Ok(mirrored)
    }
}

#[cfg(not(target_os = "macos"))]
mod elsewhere {
    use super::Window;
    use crate::retina::{Display, Mode};
    use std::sync::atomic::AtomicBool;

    const MACOS: &str = "macOS only";

    pub fn backdrop(_rgb: [u8; 3]) -> Result<(), String> {
        Err(MACOS.to_owned())
    }

    pub fn virtual_display() -> Result<(), String> {
        Err(MACOS.to_owned())
    }

    pub fn grants() -> Result<(bool, bool), String> {
        Err(MACOS.to_owned())
    }

    pub fn activate(_pid: u32) -> Result<(), String> {
        Err(MACOS.to_owned())
    }

    pub fn is_active(_pid: u32) -> Result<bool, String> {
        Err(MACOS.to_owned())
    }

    pub fn is_hidden(_pid: u32) -> Result<bool, String> {
        Err(MACOS.to_owned())
    }

    pub fn ask(_pid: u32, _quit: bool) -> Result<(), String> {
        Err(MACOS.to_owned())
    }

    pub fn app_identity(_pid: u32) -> Result<super::AppIdentity, String> {
        Err(MACOS.to_owned())
    }

    pub fn press(_pid: u32, _keys: &[(u16, u64)]) -> Result<(), String> {
        Err(MACOS.to_owned())
    }

    pub fn repeat(_: u32, _: super::Repeat, _: &AtomicBool) -> Result<u32, String> {
        Err(MACOS.to_owned())
    }

    pub fn modifiers(_pid: u32, _pairs: u32, _step: bool) -> Result<(), String> {
        Err(MACOS.to_owned())
    }

    pub fn windows(_pid: u32) -> Result<(Vec<Window>, [f64; 2]), String> {
        Err(MACOS.to_owned())
    }

    pub fn displays() -> Result<Vec<Display>, String> {
        Err(MACOS.to_owned())
    }

    pub struct Switched;

    impl Switched {
        pub fn restore(&mut self) -> Result<(), String> {
            Ok(())
        }
    }

    pub fn switch(_display: u32, _to: Mode) -> Result<Switched, String> {
        Err(MACOS.to_owned())
    }

    pub fn in_mirror_set(_display: u32) -> Result<bool, String> {
        Err(MACOS.to_owned())
    }

    pub struct Mirrored;

    impl Mirrored {
        pub fn restore(&mut self) -> Result<(), String> {
            Ok(())
        }
    }

    pub fn mirror(_main: u32, _display: u32, _to: Mode) -> Result<Mirrored, String> {
        Err(MACOS.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::{Repeat, drive_repeat};
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn finite_repeat_honors_cancel_and_always_posts_key_up() {
        let r = Repeat {
            code: 7,
            flags: 0,
            count: 10,
            delay_ms: 300,
            interval_ms: 40,
        };
        let (cancel, mut seq) = (AtomicBool::new(false), Vec::new());
        let sent = drive_repeat(
            r,
            &cancel,
            |down, rep| {
                seq.push((down, rep));
                if seq.len() == 4 {
                    cancel.store(true, Ordering::Relaxed);
                }
                Ok(())
            },
            |_| {},
        )
        .unwrap();
        assert_eq!(
            (sent, seq.first(), seq.last()),
            (3, Some(&(true, false)), Some(&(false, false)))
        );

        let (mut posted, mut downs) = (Vec::new(), 0);
        let res = drive_repeat(
            r,
            &AtomicBool::new(false),
            |down, rep| {
                if down && downs == 2 {
                    return Err("target lost focus during repeat burst".into());
                }
                downs += usize::from(down);
                posted.push((down, rep));
                Ok(())
            },
            |_| {},
        );
        assert_eq!(
            (res.is_err(), posted.as_slice()),
            (true, &[(true, false), (true, true), (false, false)][..])
        );
    }
}
