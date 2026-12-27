use std::{future::Future, sync::Arc};

use anyhow::Context;
use axum::{
    Router,
    body::Body,
    extract::{Path as AxumPath, Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use tokio::{fs::File, net::TcpListener};
use tokio_util::io::ReaderStream;

use super::{
    config::{self, ServerConfig},
    crypto,
    link::{current_unix_secs, is_valid_zip_filename},
};

#[derive(Deserialize)]
struct DownloadQuery {
    exp: u64,
    sig: String,
}

pub struct BoundServer {
    listener: TcpListener,
    app: Router,
}

pub async fn bind() -> anyhow::Result<BoundServer> {
    let config = Arc::new(config::load_server_config()?);
    let addr = config.bind_addr;

    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed to bind file server to {addr}"))?;

    println!(
        "[fileserver] listening on http://{addr} (dir: {})",
        config.log_dir.display()
    );
    Ok(BoundServer {
        listener,
        app: build_router(config),
    })
}

impl BoundServer {
    pub async fn serve<F>(self, shutdown: F) -> anyhow::Result<()>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        axum::serve(self.listener, self.app)
            .with_graceful_shutdown(shutdown)
            .await
            .context("file server exited with error")
    }
}

fn build_router(config: Arc<ServerConfig>) -> Router {
    Router::new()
        .route("/downloads/{filename}", get(download_zip))
        .with_state(config)
}

async fn download_zip(
    State(config): State<Arc<ServerConfig>>,
    AxumPath(filename): AxumPath<String>,
    Query(query): Query<DownloadQuery>,
) -> Response {
    if !is_valid_zip_filename(&filename) {
        return (StatusCode::BAD_REQUEST, "Invalid filename").into_response();
    }

    if !crypto::verify_signature(&config.secret, &filename, query.exp, &query.sig) {
        return (StatusCode::FORBIDDEN, "Invalid signature").into_response();
    }

    if current_unix_secs() > query.exp {
        return (StatusCode::GONE, "Download link has expired").into_response();
    }

    let file_path = config.log_dir.join(&filename);
    let file = match File::open(&file_path).await {
        Ok(f) => f,
        Err(_) => return (StatusCode::NOT_FOUND, "File not found").into_response(),
    };

    let metadata = match file.metadata().await {
        Ok(m) if m.is_file() => m,
        _ => return (StatusCode::NOT_FOUND, "File not found").into_response(),
    };

    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);
    let content_disposition = format!("attachment; filename=\"{filename}\"");

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/zip")
        .header(header::CONTENT_LENGTH, metadata.len())
        .header(header::CONTENT_DISPOSITION, content_disposition)
        .header(header::CACHE_CONTROL, "private, no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
