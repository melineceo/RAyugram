// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

mod tcp;

pub use tcp::NetStream;

use std::{
    future::Future,
    net::{SocketAddrV4, SocketAddrV6},
    pin::Pin,
    sync::Arc,
};

/// Application-provided connection policy. One immutable snapshot is used
/// for both the wire protocol and the socket of each sender, including retries.
pub trait Route: Send + Sync + std::fmt::Debug {
    fn open(
        &self, dc: i32, ipv4: SocketAddrV4, ipv6: SocketAddrV6,
    ) -> Pin<Box<dyn Future<Output = std::io::Result<NetStream>> + Send + '_>>;

    fn transport(&self, dc: i32) -> Box<dyn grammers_mtproto::transport::Transport + Send>;

    /// HTTP transports need an encrypted http_wait while no requests are pending.
    fn http_wait(&self) -> bool { false }

    fn client_proxy(&self) -> Option<grammers_tl_types::enums::InputClientProxy> {
        None
    }
}

/// Represents a socket address which may be proxied.
#[derive(Debug, Clone)]
pub enum ServerAddr {
    /// The application chooses the address family and opens the stream.
    Routed {
        route: Arc<dyn Route>,
        dc: i32,
        ipv4: SocketAddrV4,
        ipv6: SocketAddrV6,
    },
    /// Socket address whose connection should be proxied.
    #[cfg(feature = "proxy")]
    Proxied {
        address: std::net::SocketAddr,
        proxy: String,
    },
    /// Proxy address for direct connection.
    Tcp { address: std::net::SocketAddr },
}
