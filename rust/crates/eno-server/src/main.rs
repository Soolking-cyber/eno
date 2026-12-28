use std::{net::SocketAddr, panic, process::ExitCode, time::Duration};

use eno_server::{BUILD_SHA, DRAIN_LIMIT, Stopped};
use tokio::{net::TcpListener, signal};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .init();
    // Only the place is logged, never the message: it can quote request data.
    panic::set_hook(Box::new(|info| {
        let at = info.location().map(ToString::to_string).unwrap_or_default();
        tracing::error!(at, "panic");
    }));
    let result = match std::env::args().nth(1).as_deref() {
        None => run().await,
        Some("healthcheck") => healthcheck().await,
        Some(_) => Err("usage: eno-server [healthcheck]".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "server stopped");
            ExitCode::FAILURE
        }
    }
}

fn configured_addr() -> Result<SocketAddr, String> {
    let value = std::env::var_os("ENO_RS_ADDR").map(|value| value.to_string_lossy().into_owned());
    eno_server::listen_addr(value.as_deref())
}

async fn healthcheck() -> Result<(), Box<dyn std::error::Error>> {
    Ok(eno_server::probe(configured_addr()?).await?)
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let addr = configured_addr()?;
    let guard = eno_guard::Guard::new(eno_server::settings(|name| std::env::var(name).ok())?)?;
    let pilot = eno_server::pilot(|name| std::env::var(name).ok())?;
    let db = eno_server::database(|name| std::env::var(name).ok())?;
    let app = eno_server::app(guard, pilot, db.clone())?;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|error| format!("cannot listen on {addr}: {error}"))?;
    tracing::info!(%addr, sha = BUILD_SHA, database = db.is_some(), "listening");
    let stop = {
        let db = db.clone();
        async move {
            stop_signal().await;
            if let Some(db) = db {
                db.stop_jobs();
            }
        }
    };
    match eno_server::serve(listener, app, stop, DRAIN_LIMIT).await? {
        Stopped::Drained => tracing::info!("stopped"),
        Stopped::LimitReached => {
            tracing::warn!(limit = ?DRAIN_LIMIT, "stopped with requests still running");
        }
    }
    // Docker waits ten seconds longer than DRAIN_LIMIT. Most transactions end in five; one cut off here is rolled back,
    // or its COMMIT is with Postgres already.
    if let Some(db) = db
        && !db.shutdown(Duration::from_secs(6)).await
    {
        tracing::warn!("stopped with database work still running");
    }
    Ok(())
}

/// Docker stops a container with SIGTERM; a terminal sends SIGINT.
async fn stop_signal() {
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
