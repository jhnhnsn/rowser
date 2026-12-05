//! The Shim's check of its socket: `ROWSER_SOCKET`, else the Outpost socket.

use std::fmt;
use std::path::Path;
use std::time::Duration;

use tokio::net::UnixStream;

use crate::protocol::{Conn, Error, Hello};

/// How long a socket gets to finish the handshake before the next is tried.
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// The socket did not answer the handshake, or there is no socket.
#[derive(Debug)]
pub struct NoLink {
    /// The `Error::VersionMismatch` the socket gave, if any.
    pub mismatch: Option<Error>,
}

impl fmt::Display for NoLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no Link")
    }
}

impl std::error::Error for NoLink {}

/// The wait before the one retry of a refused Outpost socket: longer than
/// the 500 ms an Outpost can take to repair the socket of a killed one.
const REFUSED_RETRY_WAIT: Duration = Duration::from_millis(600);

/// The retry rule of a connection to the socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocketKind {
    /// No retry: `ROWSER_SOCKET`, and `rowser doctor`.
    NoRetry,
    /// One retry after `ECONNREFUSED`: the Shim's Outpost socket.
    RetryRefused,
}

/// Connects to `path` and completes the handshake. `None`: no socket.
pub async fn find_socket(
    path: Option<&Path>,
    kind: SocketKind,
) -> Result<Conn<UnixStream>, NoLink> {
    let Some(path) = path else {
        return Err(NoLink { mismatch: None });
    };
    let stream = match UnixStream::connect(path).await {
        Ok(s) => s,
        Err(e)
            if kind == SocketKind::RetryRefused
                && e.kind() == std::io::ErrorKind::ConnectionRefused =>
        {
            tokio::time::sleep(REFUSED_RETRY_WAIT).await;
            UnixStream::connect(path)
                .await
                .map_err(|_| NoLink { mismatch: None })?
        }
        Err(_) => return Err(NoLink { mismatch: None }),
    };
    handshake(stream)
        .await
        .map_err(|mismatch| NoLink { mismatch })
}

/// `Err(Some(..))`: the peer speaks another major protocol version.
async fn handshake(stream: UnixStream) -> Result<Conn<UnixStream>, Option<Error>> {
    match tokio::time::timeout(PROBE_TIMEOUT, Conn::connect(stream, Hello::current())).await {
        Ok(Ok(conn)) => Ok(conn),
        Ok(Err(e @ Error::VersionMismatch { .. })) => Err(Some(e)),
        _ => Err(None),
    }
}
