//! # rwb — Rust Web Browser
//!
//! A minimal, keyboard-driven web browser built from scratch.
//!
//! This crate exposes every subsystem as a public module so that
//! downstream tools can embed, script, or test browser internals
//! independently — in the Unix tradition of composable parts.

pub mod config;
pub mod css;
pub mod dom;
pub mod network;
pub mod parser;
pub mod renderer;
pub mod style;
pub mod tab;

#[cfg(feature = "gui")]
pub mod app;
