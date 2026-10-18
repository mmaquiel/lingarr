//! Lingarr web client: a Leptos CSR app built with Trunk (01; 09 decision 13).
//!
//! Module map (see `README.md` for how Wave 2 adds a page):
//! - [`base`]: `<base href>` handling, so the app runs under any `BASE_PATH` (01 intro; 10 §2).
//! - [`api`]: typed REST client over `gloo-net` with the G2 interceptor, one module per API area.
//! - [`events`]: the shared `/api/events` SSE stream (03; G3).
//! - [`state`]: app-wide stores (settings, theme, auth, version, active translations, toasts).
//! - [`validation`]: G8 validators and G7 save rules (pure, natively tested).
//! - [`components`]: layout and shared UI components.
//! - [`pages`]: one file per page.
//! - [`router`]: route table and the G1 guard.

pub mod api;
pub mod base;
pub mod components;
pub mod events;
pub mod pages;
pub mod router;
pub mod state;
pub mod validation;

/// Mounts the app on `<body>`.
pub fn start() {
    console_error_panic_hook::set_once();
    state::theme::apply_stored();
    leptos::mount::mount_to_body(router::App);
}
