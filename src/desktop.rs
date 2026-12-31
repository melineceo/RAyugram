//! Per-installation desktop integration. Shell actions are independent of
//! Telegram authorization and must never silently choose a recipient.
pub(crate) mod links;
mod instance;
pub(crate) mod protocols;
pub(crate) use instance::{Activation,Instance,ACTIVATE};
