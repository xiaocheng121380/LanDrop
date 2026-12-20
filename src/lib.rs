//! LanDrop's reusable LAN sharing server.
//!
//! The desktop window lives in the `landrop` binary. Keeping configuration and
//! HTTP logic in this library makes them straightforward to test and embed.

pub mod config;
pub mod web;
