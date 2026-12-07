#![cfg(target_os = "linux")]

#[allow(unsafe_code, reason = "native process and terminal APIs")]
mod platform;

pub mod admissions;
pub mod catalog;
mod child;
pub mod cleanup;
pub mod cli;
pub mod command;
pub mod config;
pub mod decision;
pub mod inbox;
pub mod launch;
mod pane;
pub mod projects;
pub mod ps;
pub mod quota;
pub mod readings;
pub mod run;
pub mod session;
pub mod slots;
pub mod wait;
