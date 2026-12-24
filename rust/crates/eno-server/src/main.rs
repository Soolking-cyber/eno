use std::{net::SocketAddr, process::ExitCode};

use tokio::{net::TcpListener, signal};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .init();
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "server stopped");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    // Loopback unless told otherwise: only nginx may reach this process.
    let addr: SocketAddr = match std::env::var("ENO_RS_ADDR") {
        Ok(value) => value.parse()?,
        Err(_) => SocketAddr::from(([127, 0, 0, 1], 3003)),
    };
    let listener = TcpListener::bind(addr).await?;
    tracing::info!(%addr, sha = eno_server::BUILD_SHA, "listening");
    axum::serve(listener, eno_server::app())
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

/// Docker stops a container with SIGTERM; a terminal sends SIGINT. Requests already running are finished.
async fn shutdown() {
    let interrupt = signal::ctrl_c();
    match signal::unix::signal(signal::unix::SignalKind::terminate()) {
        Ok(mut terminate) => {
            tokio::select! { _ = interrupt => {}, _ = terminate.recv() => {} }
        }
        Err(error) => {
            tracing::warn!(%error, "no SIGTERM handler");
            let _ = interrupt.await;
        }
    }
    tracing::info!("stopping");
}
