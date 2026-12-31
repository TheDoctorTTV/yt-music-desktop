//! A mouse click in the hidden engine page, given to its web view the way
//! the system gives it real ones. The page sees a trusted click; one made by
//! a script (`element.click()`) isn't, and YouTube's skip button is said to
//! ignore those. Only Hub::skip_ad uses it, once per press of Skip ad.
//!
//! `x` and `y` are in the page's own pixels, from its top left corner.

use tauri::WebviewWindow;

pub fn send(engine: &WebviewWindow, x: f64, y: f64) {
    let sent = engine.with_webview(move |webview| match click(&webview, x, y) {
        Ok(()) => crate::note!("Ad: click handed to the page at {x:.0},{y:.0}"),
        Err(e) => crate::warn!("Ad: couldn't click in the page: {e}"),
    });
    if let Err(e) = sent {
        crate::warn!("Ad: couldn't reach the page's web view: {e}");
    }
}

/// Linux: gives the hidden page a size, for as long as an ad plays. GTK only
/// lays out windows that are on screen, so the engine's page is 0x0 and
/// nothing in it can be pointed at. The window stays hidden. Does nothing
/// while it's open (the Debug page's Show engine window).
#[cfg(target_os = "linux")]
pub fn size_page(engine: &WebviewWindow, ad: bool) {
    use gtk::prelude::*;
    let sent = engine.with_webview(move |webview| {
        let view = webview.inner();
        if view.is_mapped() {
            return;
        }
        let (width, height) = if ad { (1200, 800) } else { (1, 1) };
        view.show(); // GTK gives hidden widgets no size
        view.realize();
        view.size_allocate(&gtk::Allocation::new(0, 0, width, height));
    });
    if let Err(e) = sent {
        crate::warn!("Ad: couldn't give the page a size: {e}");
    }
}

/// GTK drops mouse events for a window that isn't on screen
/// (gtk_widget_event checks), so WebKit's own handlers for them are called
/// directly, by emitting their signals.
#[cfg(target_os = "linux")]
fn click(webview: &tauri::webview::PlatformWebview, x: f64, y: f64) -> Result<(), String> {
    use gtk::gdk::{self, EventType, ModifierType};
    use gtk::glib::translate::{IntoGlib, ToGlibPtr, ToGlibPtrMut};
    use gtk::prelude::*;

    let view = webview.inner();
    let window = view.window().ok_or("the web view has no window")?;
    let pointer = gdk::Display::default()
        .and_then(|display| display.default_seat())
        .and_then(|seat| seat.pointer())
        .ok_or("the system has no mouse pointer")?;

    let event = |kind: EventType| {
        let mut event = gdk::Event::new(kind);
        event.set_device(Some(&pointer));
        event
    };

    let mut motion = event(EventType::MotionNotify);
    // SAFETY: a MotionNotify event is a GdkEventMotion. The event owns the
    // reference to the window it's given here.
    unsafe {
        let any: *mut gdk::ffi::GdkEvent = motion.to_glib_none_mut().0;
        let raw = any as *mut gdk::ffi::GdkEventMotion;
        (*raw).window = window.to_glib_full();
        (*raw).x = x;
        (*raw).y = y;
    }
    view.emit_by_name::<bool>("motion-notify-event", &[&motion]);

    for (kind, signal, held) in [
        (EventType::ButtonPress, "button-press-event", ModifierType::empty()),
        (EventType::ButtonRelease, "button-release-event", ModifierType::BUTTON1_MASK),
    ] {
        let mut button = event(kind);
        // SAFETY: as above; both kinds are a GdkEventButton.
        unsafe {
            let any: *mut gdk::ffi::GdkEvent = button.to_glib_none_mut().0;
            let raw = any as *mut gdk::ffi::GdkEventButton;
            (*raw).window = window.to_glib_full();
            (*raw).x = x;
            (*raw).y = y;
            (*raw).button = 1;
            (*raw).state = held.into_glib();
        }
        view.emit_by_name::<bool>(signal, &[&button]);
    }
    Ok(())
}

/// WebView2 takes input through its DevTools protocol. No mouse move first:
/// a page that isn't drawn may never answer one.
#[cfg(windows)]
fn click(webview: &tauri::webview::PlatformWebview, x: f64, y: f64) -> Result<(), String> {
    use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
    use windows_core::HSTRING;

    for (kind, held) in [("mousePressed", 1), ("mouseReleased", 0)] {
        let event = serde_json::json!({
            "type": kind, "x": x, "y": y, "button": "left", "buttons": held, "clickCount": 1
        });
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, _| {
            match result {
                Ok(()) => crate::note!("Ad: the page took {kind}"),
                Err(e) => crate::warn!("Ad: the page refused {kind}: {e}"),
            }
            Ok(())
        }));
        // SAFETY: with_webview runs this on the web view's own thread.
        unsafe {
            webview
                .controller()
                .CoreWebView2()
                .and_then(|core| {
                    core.CallDevToolsProtocolMethod(
                        &HSTRING::from("Input.dispatchMouseEvent"),
                        &HSTRING::from(event.to_string()),
                        &done,
                    )
                })
                .map_err(|e| format!("{kind}: {e}"))?;
        }
    }
    Ok(())
}
