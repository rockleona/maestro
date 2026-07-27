use std::sync::Arc;

use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use hyper_util::server::graceful::GracefulShutdown;
use log::{error, info};
use tokio::net::TcpListener;

pub mod config;
pub mod handler;
pub mod router;
pub mod utils;

use crate::config::MaestroConfig;
use crate::handler::handle_proxy_request;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    colog::init();

    let config = match MaestroConfig::from_file("maestro.toml") {
        Ok(config) => config,
        Err(e) => {
            error!("❌ Failed to load maestro.toml: {}", e);
            std::process::exit(1);
        }
    };

    let addr = MaestroConfig::server_addr(&config);
    let listener = TcpListener::bind(addr).await?;

    let routes = match router::parse_routes(config.routes()) {
        Ok(routes) => Arc::new(routes),
        Err(e) => {
            error!("❌ Invalid route configuration: {}", e);
            std::process::exit(1);
        }
    };

    info!(
        "✅ Reverse Proxy is activated at http://{}:{}",
        addr.0, addr.1
    );

    let routes_string = routes
        .iter()
        .map(|r| format!("{} -> {}://{}", r.path, r.scheme, r.authority))
        .collect::<Vec<String>>()
        .join("\n");

    info!("📄 Loaded Routes:\n{}", routes_string);

    info!("🔄 Waiting for incoming connections...");

    let client = Client::builder(TokioExecutor::new()).build_http::<hyper::body::Incoming>();
    let shared_client = Arc::new(client);
    let graceful = GracefulShutdown::new();
    let mut ctrl_c = std::pin::pin!(tokio::signal::ctrl_c());

    loop {
        tokio::select! {
            accept_result = listener.accept() => {
                let (stream, client_addr) = accept_result?;
                let client_clone = Arc::clone(&shared_client);
                let routes_clone = Arc::clone(&routes);

                let service = service_fn(move |req| {
                    handle_proxy_request(req, Arc::clone(&client_clone), client_addr, Arc::clone(&routes_clone))
                });
                let conn = http1::Builder::new()
                    .serve_connection(hyper_util::rt::TokioIo::new(stream), service);
                let conn = graceful.watch(conn);

                tokio::task::spawn(async move {
                    if let Err(err) = conn.await {
                        error!("❌ Service connection error: {:?}", err);
                    }
                });
            }
            _ = &mut ctrl_c => {
                info!("🛑 Ctrl-C received, no longer accepting new connections...");
                break;
            }
        }
    }

    info!("⏳ Waiting for in-flight requests to finish...");
    graceful.shutdown().await;
    info!("✅ Shutdown complete. Goodbye!");

    Ok(())
}
