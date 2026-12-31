//! Order of native operations for a direct call. The capture description
//! (including no microphone when muted) has already been installed.
use ntgcalls::{NTgCalls, RTCServer};

pub async fn connect(
    engine: &NTgCalls,
    peer: i64,
    servers: &[RTCServer],
    versions: &[String],
    direct: bool,
    parameters: Option<&str>,
    muted: bool,
) -> anyhow::Result<()> {
    engine.connect_p2p(peer, servers, versions, direct, parameters).await?;
    // Unlike create_call for rooms, create_p2p_call does not add an outgoing
    // track. Muting earlier only disables capture, it cannot update the peer.
    if muted {
        engine.mute(peer).await?;
    }
    Ok(())
}
