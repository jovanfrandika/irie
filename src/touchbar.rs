//! macOS Touch Bar: playable synth keys and a visualizer strip.
//!
//! Lives in the player helper (`irie player-host`). A terminal app is never
//! the frontmost app's Touch Bar owner, so this uses the same private
//! DFRFoundation "system modal" Touch Bar that tools like Pock and MTMR use:
//! it shows over whatever app is in front, with a ♪ button in the Control
//! Strip to bring it back. On Macs without a Touch Bar it does nothing.

use crate::engine::Tap;
use crate::visualizer::{Analyzer, FFT_SIZE};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBezierPath, NSButton, NSColor, NSCustomTouchBarItem, NSTextField, NSTouchBar, NSTouchBarItem,
    NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect, NSSet, NSSize, NSString};
use rodio::{OutputStream, Source};
use std::cell::RefCell;
use std::ffi::{CStr, c_void};
use std::time::Duration;

const TRAY_ID: &str = "com.frandika.irie.touchbar";
const BANDS: usize = 28;
const BAR_WIDTH: f64 = 250.0;
const KEY_WIDTH: f64 = 38.0;

/// A pentatonic scale: any combination sounds fine over most songs.
const NOTES: [(&str, f32); 8] = [
    ("C", 261.63),
    ("D", 293.66),
    ("E", 329.63),
    ("G", 392.00),
    ("A", 440.00),
    ("C", 523.25),
    ("D", 587.33),
    ("E", 659.25),
];

// ---------- synth ----------

/// A short plucked tone: sine plus a soft octave, quick attack, exponential decay.
struct Pluck {
    hz: f32,
    n: u32,
    len: u32,
}

const RATE: u32 = 48_000;

impl Iterator for Pluck {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.n >= self.len {
            return None;
        }
        let t = self.n as f32 / RATE as f32;
        self.n += 1;
        let env = (t * 120.0).min(1.0) * (-t * 5.5).exp();
        let s = (std::f32::consts::TAU * self.hz * t).sin()
            + 0.25 * (2.0 * std::f32::consts::TAU * self.hz * t).sin();
        Some(0.18 * env * s)
    }
}

impl Source for Pluck {
    fn current_span_len(&self) -> Option<usize> {
        Some((self.len - self.n) as usize)
    }
    fn channels(&self) -> u16 {
        1
    }
    fn sample_rate(&self) -> u32 {
        RATE
    }
    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f32(self.len as f32 / RATE as f32))
    }
}

// ---------- Objective-C classes ----------

pub struct KeyIvars {
    stream: RefCell<Option<OutputStream>>,
}

define_class!(
    /// Receives taps from the synth keys and the Control Strip button.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = KeyIvars]
    struct IrieTouchTarget;

    impl IrieTouchTarget {
        #[unsafe(method(key:))]
        fn key(&self, sender: &NSButton) {
            let i = sender.tag() as usize;
            let Some((_, hz)) = NOTES.get(i) else { return };
            let mut stream = self.ivars().stream.borrow_mut();
            if stream.is_none() {
                match rodio::OutputStreamBuilder::open_default_stream() {
                    Ok(mut s) => {
                        s.log_on_drop(false);
                        *stream = Some(s);
                    }
                    Err(e) => {
                        log::warn!("touch bar synth: no audio output: {e}");
                        return;
                    }
                }
            }
            if let Some(s) = stream.as_ref() {
                s.mixer().add(Pluck { hz: *hz, n: 0, len: (RATE as f32 * 0.6) as u32 });
            }
        }

        #[unsafe(method(present:))]
        fn present_action(&self, _sender: Option<&AnyObject>) {
            if let Some(bar) = TOUCH_BAR.with(|t| t.borrow().clone()) {
                present(&bar);
            }
        }
    }

    unsafe impl NSObjectProtocol for IrieTouchTarget {}
);

pub struct BarsIvars {
    levels: RefCell<Vec<f32>>,
}

define_class!(
    /// Draws the visualizer bars.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = BarsIvars]
    struct IrieBarsView;

    impl IrieBarsView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let b = self.bounds();
            let levels = self.ivars().levels.borrow();
            let n = levels.len().max(1) as f64;
            let w = b.size.width / n;
            for (i, &l) in levels.iter().enumerate() {
                let l = l.clamp(0.0, 1.0) as f64;
                let h = (l * b.size.height).max(2.0);
                // Green -> gold -> red, like irie's terminal spectrum.
                let hue = 0.36 - 0.36 * l;
                let color = NSColor::colorWithCalibratedHue_saturation_brightness_alpha(hue, 0.85, 0.95, 1.0);
                color.setFill();
                let r = NSRect::new(NSPoint::new(i as f64 * w + 1.0, 0.0), NSSize::new((w - 2.0).max(1.0), h));
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, 1.5, 1.5).fill();
            }
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            NSSize::new(BAR_WIDTH, 30.0)
        }
    }

    unsafe impl NSObjectProtocol for IrieBarsView {}
);

thread_local! {
    static TOUCH_BAR: RefCell<Option<Retained<NSTouchBar>>> = const { RefCell::new(None) };
}

// ---------- private API ----------

fn dfr_fn(name: &CStr) -> *mut c_void {
    // SAFETY: dlopen/dlsym of a system framework; null-checked by callers.
    unsafe {
        let h = libc::dlopen(
            c"/System/Library/PrivateFrameworks/DFRFoundation.framework/DFRFoundation".as_ptr(),
            libc::RTLD_NOW,
        );
        if h.is_null() {
            std::ptr::null_mut()
        } else {
            libc::dlsym(h, name.as_ptr())
        }
    }
}

fn responds(class: &AnyClass, s: Sel) -> bool {
    // SAFETY: respondsToSelector: on a class object.
    unsafe { msg_send![class, respondsToSelector: s] }
}

fn present(bar: &NSTouchBar) {
    let Some(cls) = AnyClass::get(c"NSTouchBar") else {
        return;
    };
    let id = NSString::from_str(TRAY_ID);
    // SAFETY: private, undocumented class methods; checked with respondsToSelector first.
    unsafe {
        if responds(
            cls,
            sel!(presentSystemModalTouchBar:systemTrayItemIdentifier:),
        ) {
            let _: () =
                msg_send![cls, presentSystemModalTouchBar: bar, systemTrayItemIdentifier: &*id];
        } else if responds(
            cls,
            sel!(presentSystemModalFunctionBar:systemTrayItemIdentifier:),
        ) {
            let _: () =
                msg_send![cls, presentSystemModalFunctionBar: bar, systemTrayItemIdentifier: &*id];
        }
    }
}

/// The running Touch Bar. Keep it alive for as long as it should show.
pub struct TouchBar {
    bars: Retained<IrieBarsView>,
    _target: Retained<IrieTouchTarget>,
    tray: Retained<NSCustomTouchBarItem>,
    tap: Tap,
    analyzer: Analyzer,
}

impl TouchBar {
    /// Build and show the Touch Bar. Returns None if the system doesn't
    /// support it (no private API) so the caller can carry on without it.
    pub fn start(mtm: MainThreadMarker, tap: Tap) -> Option<Self> {
        let cls = AnyClass::get(c"NSTouchBar")?;
        if !responds(
            cls,
            sel!(presentSystemModalTouchBar:systemTrayItemIdentifier:),
        ) && !responds(
            cls,
            sel!(presentSystemModalFunctionBar:systemTrayItemIdentifier:),
        ) {
            log::info!("touch bar: system-modal API not available");
            return None;
        }

        let target = IrieTouchTarget::alloc(mtm).set_ivars(KeyIvars {
            stream: RefCell::new(None),
        });
        // SAFETY: plain NSObject init.
        let target: Retained<IrieTouchTarget> = unsafe { msg_send![super(target), init] };
        let bars = IrieBarsView::alloc(mtm).set_ivars(BarsIvars {
            levels: RefCell::new(vec![0.0; BANDS]),
        });
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(BAR_WIDTH, 30.0));
        // SAFETY: NSView designated initializer.
        let bars: Retained<IrieBarsView> = unsafe { msg_send![super(bars), initWithFrame: frame] };

        let mut items: Vec<Retained<NSTouchBarItem>> = Vec::new();
        let mut ids: Vec<Retained<NSString>> = Vec::new();
        let mut add = |id: &str, view: &NSView| {
            let ident = NSString::from_str(id);
            let item =
                NSCustomTouchBarItem::initWithIdentifier(NSCustomTouchBarItem::alloc(mtm), &ident);
            item.setView(view);
            items.push(Retained::into_super(item));
            ids.push(ident);
        };

        let label = NSTextField::labelWithString(&NSString::from_str("irie"), mtm);
        add("com.frandika.irie.label", &label);
        for (i, (name, _)) in NOTES.iter().enumerate() {
            // SAFETY: target implements key:.
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(name),
                    Some(&target),
                    Some(sel!(key:)),
                    mtm,
                )
            };
            b.setTag(i as isize);
            b.widthAnchor()
                .constraintEqualToConstant(KEY_WIDTH)
                .setActive(true);
            add(&format!("com.frandika.irie.key.{i}"), &b);
        }
        add("com.frandika.irie.bars", &bars);

        let bar = NSTouchBar::new(mtm);
        bar.setDefaultItemIdentifiers(&NSArray::from_retained_slice(&ids));
        bar.setTemplateItems(&NSSet::from_retained_slice(&items));

        // Control Strip button that brings the bar back after it's dismissed.
        let tray = NSCustomTouchBarItem::initWithIdentifier(
            NSCustomTouchBarItem::alloc(mtm),
            &NSString::from_str(TRAY_ID),
        );
        // SAFETY: target implements present:.
        let note = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str("♪"),
                Some(&target),
                Some(sel!(present:)),
                mtm,
            )
        };
        tray.setView(&note);
        if let Some(item_cls) = AnyClass::get(c"NSTouchBarItem")
            && responds(item_cls, sel!(addSystemTrayItem:))
        {
            // SAFETY: private class method, checked above.
            let _: () = unsafe { msg_send![item_cls, addSystemTrayItem: &*tray] };
            let set_presence = dfr_fn(c"DFRElementSetControlStripPresenceForIdentifier");
            if !set_presence.is_null() {
                // SAFETY: (CFStringRef, Boolean) -> void; NSString is toll-free bridged.
                let f: unsafe extern "C" fn(*const AnyObject, bool) =
                    unsafe { std::mem::transmute(set_presence) };
                let id = NSString::from_str(TRAY_ID);
                unsafe { f(Retained::as_ptr(&id) as *const AnyObject, true) };
            }
        }
        let close_box = dfr_fn(c"DFRSystemModalShowsCloseBoxWhenFrontMost");
        if !close_box.is_null() {
            // SAFETY: (Boolean) -> void.
            let f: unsafe extern "C" fn(bool) = unsafe { std::mem::transmute(close_box) };
            unsafe { f(true) };
        }

        TOUCH_BAR.with(|t| *t.borrow_mut() = Some(bar.clone()));
        present(&bar);
        log::info!("touch bar: presented");

        let mut analyzer = Analyzer::default();
        analyzer.sample_rate = tap.rate();
        Some(Self {
            bars,
            _target: target,
            tray,
            tap,
            analyzer,
        })
    }

    /// Advance the visualizer; call ~30 times a second on the main thread.
    pub fn tick(&mut self) {
        self.analyzer.sample_rate = self.tap.rate();
        let has_audio = self.tap.snapshot(&mut self.analyzer.samples[..FFT_SIZE]);
        self.analyzer.update(BANDS, has_audio);
        *self.bars.ivars().levels.borrow_mut() = self.analyzer.bands.clone();
        self.bars.setNeedsDisplay(true);
    }
}

impl Drop for TouchBar {
    fn drop(&mut self) {
        // SAFETY: private class methods, checked before calling.
        unsafe {
            if let Some(cls) = AnyClass::get(c"NSTouchBar") {
                let bar = TOUCH_BAR.with(|t| t.borrow_mut().take());
                if let Some(bar) = bar
                    && responds(cls, sel!(dismissSystemModalTouchBar:))
                {
                    let _: () = msg_send![cls, dismissSystemModalTouchBar: &*bar];
                }
            }
            if let Some(item_cls) = AnyClass::get(c"NSTouchBarItem")
                && responds(item_cls, sel!(removeSystemTrayItem:))
            {
                let _: () = msg_send![item_cls, removeSystemTrayItem: &*self.tray];
            }
        }
    }
}
