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
