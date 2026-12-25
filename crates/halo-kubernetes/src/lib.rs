//! The raw client never leaves this module.
use halo_core::{ClusterSummary, InventoryProvider, Projects};
use http::{Method, Request};
use k8s_openapi::api::core::v1::{Namespace, Node};
use kube::{
    Api, Config,
    api::ListParams,
    client::{Body, ClientBuilder},
    config::{KubeConfigOptions, Kubeconfig},
};
use secrecy::ExposeSecret;
use std::{path::Path, time::Duration};
use tower::filter::FilterLayer;

mod inventory;
mod workloads;
use tokio::sync::watch;

pub struct Kubernetes {
    current: watch::Receiver<ClusterSummary>,
}

impl Kubernetes {
    pub async fn from_file(path: &Path, context: &str) -> Result<Self, &'static str> {
        let file = Kubeconfig::read_from(path).map_err(|_| "cannot read Halo kubeconfig")?;
        Self::connect(local_config(file, context).await?, context).await
    }

    pub async fn in_cluster() -> Result<Self, &'static str> {
        let config =
            Config::incluster().map_err(|_| "missing in-cluster service account configuration")?;
        Self::connect(config, "in-cluster").await
    }

    async fn connect(mut config: Config, name: &str) -> Result<Self, &'static str> {
        validate_origin(&config)?;
        config.proxy_url = None;
        config.default_retry = false;
        let client = ClientBuilder::try_from(config)
            .map_err(|_| "cannot initialize Kubernetes TLS or credentials")?
            .with_layer(&FilterLayer::new(allow_read))
            .build();
        Self::start(client, name.to_owned()).await
    }

    async fn start(client: kube::Client, name: String) -> Result<Self, &'static str> {
        let nodes = Api::all(client.clone());
        let namespaces = Api::all(client.clone());
        let mut initial = read_nodes(&nodes, &name).await?;
        let (projects, workloads) =
            tokio::join!(read_projects(&namespaces), workloads::discover(&client));
        set_projects(&mut initial, projects);
        initial.workloads = Some(workloads);
        let (tx, current) = watch::channel(initial);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = tx.closed() => break,
                    _ = tokio::time::sleep(Duration::from_secs(30)) => {}
                }
                let (snapshot, projects, inventory) = tokio::join!(
                    read_nodes(&nodes, &name),
                    read_projects(&namespaces),
                    workloads::discover(&client)
                );
                tx.send_modify(|current| {
                    match snapshot {
                        Ok(next) => *current = next,
                        Err(_) => current.stale = true,
                    }
                    set_projects(current, projects);
                    current.workloads = Some(inventory);
                });
            }
        });
        Ok(Self { current })
    }
}

fn set_projects(snapshot: &mut ClusterSummary, projects: Projects) {
    snapshot.namespaces = match &projects {
        Projects::Ready { items } => Some(items.len()),
        _ => None,
    };
    snapshot.projects = projects;
}

async fn read_projects(api: &Api<Namespace>) -> Projects {
    let params = ListParams::default().limit(500);
    match tokio::time::timeout(Duration::from_secs(10), api.list(&params)).await {
        Ok(Ok(list)) if list.metadata.continue_.as_deref().is_none_or(str::is_empty) => {
            inventory::projects(list.items)
        }
        Ok(Err(kube::Error::Api(status))) if status.code == 403 => Projects::Forbidden,
        _ => Projects::Unavailable,
    }
}

async fn read_nodes(nodes: &Api<Node>, name: &str) -> Result<ClusterSummary, &'static str> {
    let params = ListParams::default().limit(500);
    match tokio::time::timeout(Duration::from_secs(10), nodes.list(&params)).await {
        Ok(Ok(list))
            if list
                .metadata
                .continue_
                .as_deref()
                .is_some_and(|c| !c.is_empty()) =>
        {
            Err("incomplete Kubernetes node list")
        }
        Ok(Ok(list)) => inventory::snapshot(name, list.items),
        Ok(Err(kube::Error::Api(status))) if matches!(status.code, 401 | 403) => {
            Err("Kubernetes node list access denied")
        }
        Ok(Err(_)) => Err("Kubernetes node list failed"),
        Err(_) => Err("Kubernetes node list timed out"),
    }
}

impl InventoryProvider for Kubernetes {
    fn cluster(&self) -> Option<ClusterSummary> {
        Some(self.current.borrow().clone())
    }
}

fn validate_origin(config: &Config) -> Result<(), &'static str> {
    let url = &config.cluster_url;
    if url.scheme_str() != Some("https")
        || url.host().is_none()
        || url.authority().is_some_and(|a| a.as_str().contains('@'))
        || url.path() != "/"
        || url.query().is_some()
        || config.accept_invalid_certs
    {
        return Err("expected a verified HTTPS Kubernetes API origin");
    }
    Ok(())
}

// Inspect the relative request before the client adds its base URL and credentials.
fn allow_read(request: Request<Body>) -> Result<Request<Body>, &'static str> {
    let uri = request.uri().to_string();
    if request.method() == Method::GET
        && (workloads::COLLECTIONS.iter().any(|(_, path)| *path == uri)
            || matches!(
                uri.as_str(),
                "/api/v1/nodes?&limit=500"
                    | "/api/v1/nodes?limit=500"
                    | "/api/v1/namespaces?&limit=500"
                    | "/api/v1/namespaces?limit=500"
            ))
    {
        Ok(request)
    } else {
        Err("Kubernetes request outside the Halo read allowlist")
    }
}

async fn local_config(file: Kubeconfig, context: &str) -> Result<Config, &'static str> {
    if context.trim().is_empty() {
        return Err("explicit Kubernetes context required");
    }
    let opts = KubeConfigOptions {
        context: Some(context.into()),
        ..Default::default()
    };
    let mut config = Config::from_custom_kubeconfig(file, &opts)
        .await
        .map_err(|_| "invalid Halo kubeconfig or context")?;
    let auth = &config.auth_info;
    if auth
        .token
        .as_ref()
        .is_none_or(|t| t.expose_secret().trim().is_empty())
        || auth.exec.is_some()
        || auth.auth_provider.is_some()
        || auth.token_file.is_some()
        || auth.username.is_some()
        || auth.password.is_some()
        || auth.client_certificate.is_some()
        || auth.client_certificate_data.is_some()
        || auth.client_key.is_some()
        || auth.client_key_data.is_some()
        || auth.impersonate.is_some()
        || auth.impersonate_uid.is_some()
        || auth.impersonate_groups.is_some()
        || auth.impersonate_user_extra.is_some()
    {
        return Err(
            "Halo requires a dedicated bearer token without additional authentication or impersonation",
        );
    }
    // Only carry the selected token into the transport.
    config.auth_info = kube::config::AuthInfo {
        token: config.auth_info.token,
        ..Default::default()
    };
    Ok(config)
}

#[cfg(test)]
mod tests;
