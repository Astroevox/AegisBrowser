Wry 0.53.5, from the pinned crates.io source, under the included MIT and Apache 2.0 licenses.
The Windows builder exposes with_profile_name and passes it to WebView2 controller
options in src/webview2/mod.rs. A requested profile must never fall back to the
default profile, which can run user extensions.

The new-window handler also attaches the main thread dispatcher. Upstream only
attaches it with custom protocols, so `NewWindowResponse::Create` hung on web pages.

WebKitGTK and WKWebView report the chosen destination on completion or failure.
This keeps concurrent downloads from the same URL distinct. WebKitGTK also tracks
failures per download so that one error cannot affect later transfers.

WebView2 IPC messages whose source address the http crate rejects are dropped
instead of panicking (release builds use panic=abort).

WebKitGTK views inside a gtk::Fixed also get `Fixed::move_` and a new size request
in set_bounds. Upstream only calls size_allocate, which GtkFixed overrides on its
next layout pass with the size requested at creation: the views stayed at their
first size when the window was maximized.
