//! macOS Touch Bar: playback buttons, theme / visualizer switches, and a
//! visualizer strip that moves with the music in the current theme's colors.
//!
//! Lives in the player helper (`irie player-host`). A terminal app is never
//! the frontmost app's Touch Bar owner, so this uses the same private
//! DFRFoundation "system modal" Touch Bar that tools like Pock and MTMR use:
//! it shows over whatever app is in front, with a ♪ button in the Control
//! Strip to bring it back. On Macs without a Touch Bar it does nothing.
//!
//! Button presses are written to stdout as `{"type":"touchbar","action":...}`
//! for irie to act on; irie sends back the state to display (`set_state`).

use crate::tap::Tap;
use crate::theme::{ThemeName, th};
use crate::visualizer::{Analyzer, FFT_SIZE, Mode};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBezierPath, NSButton, NSColor, NSCustomTouchBarItem, NSTouchBar, NSTouchBarItem, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect, NSSet, NSSize, NSString};
use ratatui::style::Color;
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_void};
use std::io::Write;

const TRAY_ID: &str = "com.frandika.irie.touchbar";
const BANDS: usize = 36;
// The system-modal bar has roughly 650-680 pt next to the Control Strip, and
// items that don't fit are silently hidden, so keep the total well under that.
const VIZ_WIDTH: f64 = 320.0;
const BUTTON_WIDTH: f64 = 34.0;
const WAVE_POINTS: usize = 140;

/// Buttons, in order: (identifier suffix, initial title, action sent to irie).
const BUTTONS: [(&str, &str, &str); 7] = [
    ("prev", "⏮", "prev"),
    ("toggle", "▶", "toggle"),
    ("stop", "⏹", "stop"),
    ("next", "⏭", "next"),
    ("repeat", "↻", "repeat"),
    ("theme", "T", "theme"),
    ("visual", "V", "visual"),
];

// ---------- Objective-C classes ----------

define_class!(
    /// Receives button taps and the Control Strip button.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct IrieTouchTarget;

    impl IrieTouchTarget {
        #[unsafe(method(button:))]
        fn button(&self, sender: &NSButton) {
            let Some((_, _, action)) = BUTTONS.get(sender.tag() as usize) else { return };
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "{}", serde_json::json!({ "type": "touchbar", "action": action }));
            let _ = out.flush();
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

pub struct VizIvars {
    levels: RefCell<Vec<f32>>,
    wave: RefCell<Vec<f32>>,
    mode: Cell<Mode>,
}

define_class!(
    /// Draws the visualizer in the current theme and style.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = VizIvars]
    struct IrieVizView;

    impl IrieVizView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let b = self.bounds();
            match self.ivars().mode.get() {
                Mode::Wave => draw_wave(&self.ivars().wave.borrow(), b),
                mode => draw_bars(&self.ivars().levels.borrow(), b, mode == Mode::Mirror),
            }
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            NSSize::new(VIZ_WIDTH, 30.0)
        }
    }

    unsafe impl NSObjectProtocol for IrieVizView {}
);

thread_local! {
    static TOUCH_BAR: RefCell<Option<Retained<NSTouchBar>>> = const { RefCell::new(None) };
}

// ---------- drawing ----------

fn rgb(c: Color) -> Option<(f64, f64, f64)> {
    match c {
        Color::Rgb(r, g, b) => Some((r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0)),
        Color::White => Some((1.0, 1.0, 1.0)),
        Color::Black => Some((0.0, 0.0, 0.0)),
        _ => None,
    }
}

fn ns(c: (f64, f64, f64), alpha: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(c.0, c.1, c.2, alpha)
}

fn lum(c: (f64, f64, f64)) -> f64 {
    0.2126 * c.0 + 0.7152 * c.1 + 0.0722 * c.2
}

/// The Touch Bar is always black, so halftone themes draw with whichever of
/// their ink and paper colors is lighter.
fn halftone_ink() -> (f64, f64, f64) {
    let t = th();
    let fg = rgb(t.fg).unwrap_or((0.9, 0.9, 0.9));
    match rgb(t.bg) {
        Some(bg) if lum(bg) > lum(fg) => bg,
        _ => fg,
    }
}

/// The theme's accent → gold → red gradient at height fraction `f`.
fn gradient(f: f64) -> (f64, f64, f64) {
    let t = th();
    let (a, g, r) = (
        rgb(t.accent).unwrap_or((0.12, 0.84, 0.38)),
        rgb(t.gold).unwrap_or((0.98, 0.78, 0.16)),
        rgb(t.red).unwrap_or((0.9, 0.24, 0.2)),
    );
    let mix = |x: (f64, f64, f64), y: (f64, f64, f64), k: f64| {
        (
            x.0 + (y.0 - x.0) * k,
            x.1 + (y.1 - x.1) * k,
            x.2 + (y.2 - x.2) * k,
        )
    };
    if f < 0.55 {
        mix(a, g, f / 0.55)
    } else {
        mix(g, r, (f - 0.55) / 0.45)
    }
}

fn fill_rect(x: f64, y: f64, w: f64, h: f64) {
    let r = NSRect::new(NSPoint::new(x, y), NSSize::new(w.max(0.5), h.max(0.5)));
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(r, 1.0, 1.0).fill();
}

fn dot(cx: f64, cy: f64, radius: f64) {
    let r = NSRect::new(
        NSPoint::new(cx - radius, cy - radius),
        NSSize::new(radius * 2.0, radius * 2.0),
    );
    NSBezierPath::bezierPathWithOvalInRect(r).fill();
}

fn draw_bars(levels: &[f32], b: NSRect, mirror: bool) {
    let n = levels.len().max(1) as f64;
    let w = b.size.width / n;
    let h = b.size.height;
    let halftone = th().halftone;
    let ink = halftone_ink();
    for (i, &l) in levels.iter().enumerate() {
        let l = (l as f64).clamp(0.0, 1.0);
        let x = i as f64 * w;
        let (base, span) = if mirror { (h / 2.0, h / 2.0) } else { (0.0, h) };
        let top = l * span;
        if halftone {
            // Rows of dots that shrink toward the top: newsprint halftone.
            let step = 3.4;
            let mut y = 1.7;
            while y <= top.max(1.7) {
                let frac = y / span;
                let radius = (1.45 * (1.0 - 0.55 * frac)).max(0.5);
                ns(ink, 1.0).setFill();
                dot(x + w / 2.0, base + y - 1.0, radius);
                if mirror {
                    ns(ink, 0.45).setFill();
                    dot(x + w / 2.0, base - y + 1.0, radius);
                }
                y += step;
            }
        } else {
            // Draw in slices so the colour climbs the theme gradient.
            let slices = 6;
            for s in 0..slices {
                let y0 = top * s as f64 / slices as f64;
                let y1 = top * (s + 1) as f64 / slices as f64;
                let c = gradient(y1 / span);
                ns(c, 1.0).setFill();
                fill_rect(
                    x + 1.0,
                    base + y0,
                    w - 2.0,
                    (y1 - y0).max(if s == 0 { 1.5 } else { 0.0 }),
                );
                if mirror {
                    ns(c, 0.45).setFill();
                    fill_rect(x + 1.0, base - y1, w - 2.0, y1 - y0);
                }
            }
        }
    }
}

fn draw_wave(samples: &[f32], b: NSRect) {
    if samples.len() < 2 {
        return;
    }
    let mid = b.size.height / 2.0;
    let step = b.size.width / (samples.len() - 1) as f64;
    let path = NSBezierPath::bezierPath();
    for (i, &s) in samples.iter().enumerate() {
        let p = NSPoint::new(
            i as f64 * step,
            mid + (s as f64 * 2.5).clamp(-1.0, 1.0) * (mid - 1.5),
        );
        if i == 0 {
            path.moveToPoint(p)
        } else {
            path.lineToPoint(p)
        }
    }
    path.setLineWidth(1.6);
    let peak = samples.iter().fold(0f32, |m, s| m.max(s.abs())) as f64;
    let c = if th().halftone {
        halftone_ink()
    } else {
        gradient((peak * 2.5).min(1.0))
    };
    ns(c, 1.0).setStroke();
    path.stroke();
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

// ---------- public ----------

/// The running Touch Bar. Keep it alive for as long as it should show.
pub struct TouchBar {
    viz: Retained<IrieVizView>,
    buttons: Vec<Retained<NSButton>>,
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

        // SAFETY: plain NSObject init.
        let target: Retained<IrieTouchTarget> =
            unsafe { msg_send![IrieTouchTarget::alloc(mtm), init] };
        let viz = IrieVizView::alloc(mtm).set_ivars(VizIvars {
            levels: RefCell::new(vec![0.0; BANDS]),
            wave: RefCell::new(Vec::new()),
            mode: Cell::new(Mode::Bars),
        });
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(VIZ_WIDTH, 30.0));
        // SAFETY: NSView designated initializer.
        let viz: Retained<IrieVizView> = unsafe { msg_send![super(viz), initWithFrame: frame] };

        let mut items: Vec<Retained<NSTouchBarItem>> = Vec::new();
        let mut ids: Vec<Retained<NSString>> = Vec::new();
        let mut add = |id: &str, view: &NSView| {
            let ident = NSString::from_str(id);
            let item =
                NSCustomTouchBarItem::initWithIdentifier(NSCustomTouchBarItem::alloc(mtm), &ident);
            item.setView(view);
            // If space ever runs short, hide a button before the visualizer.
            item.setVisibilityPriority(if id.ends_with(".viz") {
                objc2_app_kit::NSTouchBarItemPriorityHigh
            } else {
                0.0
            });
            items.push(Retained::into_super(item));
            ids.push(ident);
        };

        let mut buttons = Vec::new();
        for (i, (id, title, _)) in BUTTONS.iter().enumerate() {
            // SAFETY: target implements button:.
            let b = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::from_str(title),
                    Some(&target),
                    Some(sel!(button:)),
                    mtm,
                )
            };
            b.setTag(i as isize);
            b.widthAnchor()
                .constraintEqualToConstant(BUTTON_WIDTH)
                .setActive(true);
            add(&format!("com.frandika.irie.{id}"), &b);
            buttons.push(b);
        }
        add("com.frandika.irie.viz", &viz);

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
            viz,
            buttons,
            _target: target,
            tray,
            tap,
            analyzer,
        })
    }

    /// Show irie's current state: play/pause, repeat, theme and visual style.
    pub fn set_state(&mut self, state: &serde_json::Value) {
        let s = |k: &str| state.get(k).and_then(|v| v.as_str()).unwrap_or_default();
        if let Ok(theme) = serde_json::from_value::<ThemeName>(state["theme"].clone()) {
            crate::theme::set(theme);
            if let Ok(p) = serde_json::from_value(state["palette"].clone()) {
                crate::theme::set_auto_palette(p);
            }
        }
        let mode = match s("visual") {
            "mirror" => Mode::Mirror,
            "oscilloscope" => Mode::Wave,
            _ => Mode::Bars,
        };
        self.viz.ivars().mode.set(mode);
        let playing = state
            .get("playing")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        // Plain text, no emoji: ↻ off, ↻ on an accent-colored button for
        // repeat all, ↻1 for repeat one.
        let (repeat, on) = match s("repeat") {
            "context" => ("↻", true),
            "track" => ("↻1", true),
            _ => ("↻", false),
        };
        self.buttons[1].setTitle(&NSString::from_str(if playing { "⏸" } else { "▶" }));
        let rb = &self.buttons[4];
        rb.setTitle(&NSString::from_str(repeat));
        let accent = if th().halftone {
            halftone_ink()
        } else {
            rgb(th().accent).unwrap_or((0.12, 0.84, 0.38))
        };
        // On a light (halftone) ink, dark text keeps the symbol readable.
        let text = if lum(accent) > 0.6 {
            (0.08, 0.08, 0.08)
        } else {
            (1.0, 1.0, 1.0)
        };
        if on {
            rb.setBezelColor(Some(&ns(accent, 1.0)));
            rb.setContentTintColor(Some(&ns(text, 1.0)));
        } else {
            rb.setBezelColor(None);
            rb.setContentTintColor(None);
        }
        self.viz.setNeedsDisplay(true);
    }

    /// Advance the visualizer; call ~30 times a second on the main thread.
    pub fn tick(&mut self) {
        self.analyzer.sample_rate = self.tap.rate();
        let has_audio = self.tap.snapshot(&mut self.analyzer.samples[..FFT_SIZE]);
        self.analyzer.update(BANDS, has_audio);
        crate::theme::tick(self.analyzer.pulse);
        *self.viz.ivars().levels.borrow_mut() = self.analyzer.bands.clone();
        if self.viz.ivars().mode.get() == Mode::Wave {
            let s = &self.analyzer.samples;
            let span = s.len().min(1024);
            let start = s.len() - span;
            let wave: Vec<f32> = (0..WAVE_POINTS)
                .map(|i| s[start + i * span / WAVE_POINTS])
                .collect();
            *self.viz.ivars().wave.borrow_mut() = wave;
        }
        self.viz.setNeedsDisplay(true);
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
