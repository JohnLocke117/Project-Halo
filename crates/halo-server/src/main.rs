mod config;
mod mock;
mod routes;

use tokio::{net::TcpListener, signal};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();
    let address = config::bind_address()?;
    let listener = TcpListener::bind(address).await?;
    tracing::info!(%address, mode = "mock", "Halo listening");
    axum::serve(listener, routes::router(mock::MockInventory))
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

async fn shutdown() {
    #[cfg(unix)]
    {
        let mut term = signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("register SIGTERM handler");
        tokio::select! {
            result = signal::ctrl_c() => result.expect("listen for Ctrl-C"),
            _ = term.recv() => (),
        }
    }
    #[cfg(not(unix))]
    signal::ctrl_c().await.expect("listen for Ctrl-C");
    tracing::info!("Shutting down");
}
