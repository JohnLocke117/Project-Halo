mod config;
mod inspection;
mod routes;

use config::Mode;
use halo_kubernetes::Kubernetes;
use tokio::{net::TcpListener, signal};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();
    let (address, mode) = config::load()?;
    let (provider, source) = match mode {
        Mode::Kubeconfig { path, context } => {
            (Kubernetes::from_file(&path, &context).await?, "kubeconfig")
        }
        Mode::InCluster => (Kubernetes::in_cluster().await?, "in-cluster"),
    };
    let protected = inspection::router(provider.inspector())?;
    let app = routes::router(provider).merge(protected);
    let listener = TcpListener::bind(address).await?;
    tracing::info!(%address, mode = source, "Halo listening");
    axum::serve(listener, app)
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
