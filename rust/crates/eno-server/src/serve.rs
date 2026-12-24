use std::{future::Future, io, net::SocketAddr, time::Duration};

use axum::Router;
use tokio::{net::TcpListener, sync::oneshot, time::sleep};

/// How long running requests may take after a stop signal. Must stay below `stop_grace_period` in
/// infra/vn-node/rs/rs.compose.yml, after which Docker kills the process; eno-rs-deploy.test.sh compares the two.
pub const DRAIN_LIMIT: Duration = Duration::from_secs(20);

#[derive(Debug, PartialEq, Eq)]
pub enum Stopped {
    /// Every request that was running has been answered.
    Drained,
    /// The limit passed first; what was still running is cut off.
    LimitReached,
}

/// Serves until `stop` resolves, then accepts nothing new and waits at most `limit` for running requests.
pub async fn serve(
    listener: TcpListener,
    app: Router,
    stop: impl Future<Output = ()> + Send + 'static,
    limit: Duration,
) -> io::Result<Stopped> {
    let (stopping, stopped) = oneshot::channel();
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        stop.await;
        // The receiver lives as long as the server future, so a failed send has nobody to tell.
        let _ = stopping.send(());
    });
    let deadline = async {
        // An error means the server future ended first, and the other branch reports that.
        if stopped.await.is_err() {
            std::future::pending::<()>().await;
        }
        sleep(limit).await;
    };
    tokio::select! {
        result = server.into_future() => result.map(|()| Stopped::Drained),
        () = deadline => Ok(Stopped::LimitReached),
    }
}

/// The address to listen on, from `ENO_RS_ADDR`. Loopback unless told otherwise: only nginx may reach this process.
pub fn listen_addr(value: Option<&str>) -> Result<SocketAddr, String> {
    match value {
        None => Ok(SocketAddr::from(([127, 0, 0, 1], 3003))),
        Some(value) => value.parse().map_err(|_| {
            format!(
                "ENO_RS_ADDR must be an IP address and port such as 127.0.0.1:3003, got {value:?}"
            )
        }),
    }
}
