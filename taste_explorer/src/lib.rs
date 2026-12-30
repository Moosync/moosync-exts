//! Taste Explorer: recommendations, Taste Mix playlists and smart playlists.
//!
//! Everything in this crate is plain Rust with no calls to the host, so it can
//! be unit tested natively. `main.rs` is the thin WASM entry point around it.

pub mod engine;
pub mod online;
pub mod playlists;
pub mod runtime;
pub mod service;
pub mod songs;
pub mod taste;

#[cfg(test)]
mod runtime_test;
#[cfg(test)]
mod service_test;
#[cfg(test)]
mod songs_test;
