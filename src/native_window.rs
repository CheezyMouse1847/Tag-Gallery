//! Native desktop window (GTK3 + WebKitGTK via wry).
//!
//! Only compiled with `--features native-window` (requires system
//! `webkit2gtk-4.1` and `gtk+-3.0` development libraries). The embedded
//! HTTP server runs on a background thread (see `run_native_app_blocking`
//! in main.rs); this module owns the main thread and blocks in the GTK
//! main loop until the window is closed. Building the webview through
//! wry's GTK backend (rather than a raw window handle) is what makes
//! the window work on both Wayland and X11 sessions.

use gtk::prelude::*;
use wry::{WebViewBuilder, WebViewBuilderExtUnix};

enum WindowAction {
    Minimize,
    Restore,
    SetSober(bool),
}

/// gtk::Window is not Send/Sync, so server threads talk to the GTK main
/// loop through this channel (polled by a 100 ms timeout in run()).
static TX: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<WindowAction>>> =
    std::sync::OnceLock::new();

/// Minimize the native window. No-op before the window exists.
pub fn minimize() {
    if let Some(tx) = TX.get() {
        let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(WindowAction::Minimize);
    }
}

/// Switch window title/icon between Tag Gallery and Sober camouflage.
pub fn set_sober(on: bool) {
    if let Some(tx) = TX.get() {
        let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(WindowAction::SetSober(on));
    }
}

/// Restore/un-minimize the native window.
pub fn restore() {
    if let Some(tx) = TX.get() {
        let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(WindowAction::Restore);
    }
}

/// Open the Tag Gallery window pointing at the local server and block
/// until the user closes it.
pub fn run(url: &str) {
    gtk::init().expect("nie udało się zainicjować GTK (brak połączenia z serwerem graficznym?)");

    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title("Tag Gallery");
    window.set_default_size(1320, 860);
    window.set_icon_name(Some("tag-gallery"));

    let _webview = WebViewBuilder::new()
        .with_url(url)
        .build_gtk(&window)
        .expect("nie udało się utworzyć widoku WebKit w oknie Tag Gallery");

    window.connect_destroy(|_| gtk::main_quit());
    let (tx, rx) = std::sync::mpsc::channel::<WindowAction>();
    let _ = TX.set(std::sync::Mutex::new(tx));
    let win_clone = window.clone();
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
        while let Ok(action) = rx.try_recv() {
            match action {
                WindowAction::Minimize => win_clone.iconify(),
                WindowAction::Restore => {
                    win_clone.deiconify();
                    win_clone.present();
                }
                WindowAction::SetSober(on) => {
                    if on {
                        win_clone.set_title("Sober");
                        let has_sober = gtk::IconTheme::default().map(|t| t.has_icon("sober")).unwrap_or(false);
                        if has_sober {
                            win_clone.set_icon_name(Some("sober"));
                        } else {
                            win_clone.set_icon_name(Some("applications-games"));
                        }
                    } else {
                        win_clone.set_title("Tag Gallery");
                        win_clone.set_icon_name(Some("tag-gallery"));
                    }
                }
            }
        }
        gtk::glib::ControlFlow::Continue
    });
    window.show_all();

    // SIGTERM/SIGINT (e.g. `kill`, systemd stop, Ctrl+C in a terminal)
    // must also leave the GTK loop; otherwise only closing the window exits.
    gtk::glib::unix_signal_add(15, || {
        gtk::main_quit();
        gtk::glib::ControlFlow::Continue
    });
    gtk::glib::unix_signal_add(2, || {
        gtk::main_quit();
        gtk::glib::ControlFlow::Continue
    });

    gtk::main();
}
