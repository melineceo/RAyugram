//! Telegram connection preferences, validation and DC connectors for RAyugram.
mod config;
pub use config::*;

mod links;

mod wire;

mod storage;
pub use storage::Stored;

mod system;

mod http;

mod socket;

mod tls;

mod web;
pub use web::{WebHost,WebInput,WebPage};
mod route;
