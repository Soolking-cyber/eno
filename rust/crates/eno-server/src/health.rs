use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_db::Db;
use serde::Serialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

use crate::{BUILD_SHA, no_store};

#[derive(Serialize)]
struct Health {
    ok: bool,
    sha: &'static str,
}

#[derive(Serialize)]
struct Ready<'a> {
    ok: bool,
    sha: &'static str,
    failing: &'a [&'static str],
}

#[derive(Serialize)]
struct PublicHealth {
    ok: bool,
}

/// The process is up. Never touches a dependency: a slow database must not make a restart loop.
pub(crate) async fn healthz() -> Response {
    no_store(
        Json(Health {
            ok: true,
            sha: BUILD_SHA,
        })
        .into_response(),
    )
}

/// The one health path nginx may publish, so it does not name the build.
pub(crate) async fn public_healthz() -> Response {
    no_store(Json(PublicHealth { ok: true }).into_response())
}

/// This slot may take traffic. The deploy waits for it before it moves anything.
pub(crate) async fn readyz(State(db): State<Option<Db>>) -> Response {
    ready_response(&failing_dependencies(db.as_ref()).await)
}

/// Names of the dependencies that do not answer. The database counts only where the server is told to use one.
async fn failing_dependencies(db: Option<&Db>) -> Vec<&'static str> {
    let mut failing = Vec::new();
    if let Some(db) = db
        && let Err(error) = db.ready().await
    {
        tracing::warn!(%error, "the database does not answer");
        failing.push("database");
    }
    failing
}

fn ready_response(failing: &[&'static str]) -> Response {
    let status = if failing.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    let body = Ready {
        ok: failing.is_empty(),
        sha: BUILD_SHA,
        failing,
    };
    no_store((status, Json(body)).into_response())
}

/// Asks a running server on this machine for `/healthz`. The image has no shell or curl, so its health check is this binary.
pub async fn probe(listen: SocketAddr) -> io::Result<()> {
    let ip = match listen.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    let target = SocketAddr::new(ip, listen.port());
    timeout(Duration::from_secs(3), async {
        let mut stream = TcpStream::connect(target).await?;
        stream
            .write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await?;
        let mut status = [0; 12];
        stream.read_exact(&mut status).await?;
        if &status == b"HTTP/1.1 200" {
            Ok(())
        } else {
            Err(io::Error::other("/healthz did not answer 200"))
        }
    })
    .await
    .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dependency_that_does_not_answer_makes_the_slot_unready() {
        assert_eq!(ready_response(&[]).status(), StatusCode::OK);
        assert_eq!(
            ready_response(&["database"]).status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }
}
