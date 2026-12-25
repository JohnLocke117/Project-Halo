use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    routing::get,
};
use halo_core::{ClusterSummary, InventoryProvider, Project, Projects, Workload, Workloads};
use std::sync::Arc;

type Inventory = Arc<dyn InventoryProvider>;

pub fn router(provider: impl InventoryProvider + 'static) -> Router {
    Router::new()
        .route("/healthz", get(async || "ok"))
        .route("/readyz", get(ready))
        .route("/api/v1/cluster", get(cluster))
        .route("/api/v1/metrics", get(metrics))
        .route("/api/v1/metrics/history", get(history))
        .route("/api/v1/projects", get(projects))
        .route("/api/v1/projects/{namespace}", get(project))
        .route(
            "/api/v1/projects/{namespace}/workloads",
            get(project_workloads),
        )
        .route("/api/v1/workloads/{namespace}/{kind}/{name}", get(workload))
        .route("/api/v1/pods/{namespace}/{name}", get(pod))
        .with_state(Arc::new(provider) as Inventory)
}

async fn metrics(
    State(provider): State<Inventory>,
) -> Result<Json<halo_core::metrics::Metrics>, ApiError> {
    provider.metrics().map(Json).ok_or((
        StatusCode::SERVICE_UNAVAILABLE,
        Json(serde_json::json!({"error":"metrics_initializing"})),
    ))
}

async fn history(
    State(provider): State<Inventory>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Json<Vec<halo_core::metrics::Point>> {
    Json(provider.history(params.get("scope").map_or("cluster", String::as_str)))
}

async fn ready(State(provider): State<Inventory>) -> StatusCode {
    if provider.cluster().is_some_and(|snapshot| !snapshot.stale) {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    }
}

async fn cluster(
    State(provider): State<Inventory>,
) -> Result<Json<ClusterSummary>, (StatusCode, Json<serde_json::Value>)> {
    provider.cluster().map(Json).ok_or((
        StatusCode::SERVICE_UNAVAILABLE,
        Json(serde_json::json!({"error":"inventory_unavailable"})),
    ))
}

type ApiError = (StatusCode, Json<serde_json::Value>);

async fn projects(state: State<Inventory>) -> Result<Json<Vec<Project>>, ApiError> {
    project_items(cluster(state).await?.0.projects).map(Json)
}

fn project_items(projects: Projects) -> Result<Vec<Project>, ApiError> {
    match projects {
        Projects::Ready { items } => Ok(items),
        Projects::Forbidden => Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({"error":"namespace_list_forbidden"})),
        )),
        Projects::Unavailable => Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"error":"projects_unavailable"})),
        )),
    }
}

async fn project(
    state: State<Inventory>,
    Path(namespace): Path<String>,
) -> Result<Json<Project>, ApiError> {
    projects(state)
        .await?
        .0
        .into_iter()
        .find(|item| item.namespace == namespace)
        .map(Json)
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({"error":"project_not_found"})),
            )
        })
}

async fn project_workloads(
    state: State<Inventory>,
    Path(namespace): Path<String>,
) -> Result<Json<Workloads>, ApiError> {
    let snapshot = cluster(state).await?.0;
    let projects = project_items(snapshot.projects)?;
    if !projects.iter().any(|item| item.namespace == namespace) {
        return Err((
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({"error":"project_not_found"})),
        ));
    }
    let mut data = snapshot.workloads.ok_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"error":"workloads_unavailable"})),
        )
    })?;
    data.items.retain(|item| item.namespace == namespace);
    Ok(Json(data))
}

async fn workload(
    state: State<Inventory>,
    Path((namespace, kind, name)): Path<(String, String, String)>,
) -> Result<Json<Workload>, ApiError> {
    let data = project_workloads(state, Path(namespace)).await?.0;
    if data.forbidden.iter().any(|k| k.eq_ignore_ascii_case(&kind)) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({"error":"workload_forbidden"})),
        ));
    }
    if data
        .unavailable
        .iter()
        .any(|k| k.eq_ignore_ascii_case(&kind))
    {
        return Err((
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({"error":"workload_unavailable"})),
        ));
    }
    data.items
        .into_iter()
        .find(|item| item.name == name && item.kind.eq_ignore_ascii_case(&kind))
        .map(Json)
        .ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({"error":"workload_not_found"})),
            )
        })
}

async fn pod(
    state: State<Inventory>,
    Path((namespace, name)): Path<(String, String)>,
) -> Result<Json<Workload>, ApiError> {
    workload(state, Path((namespace, "Pod".into(), name))).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
        response::Response,
    };
    use halo_core::{Mode, NodeCounts};
    use serde_json::json;
    use tower::ServiceExt;

    struct Pending;
    impl InventoryProvider for Pending {
        fn cluster(&self) -> Option<ClusterSummary> {
            None
        }
    }

    async fn request(app: Router, method: &str, path: &str) -> Response {
        app.oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn liveness_is_independent_of_inventory() {
        for (path, status) in [
            ("/healthz", 200),
            ("/readyz", 503),
            ("/api/v1/cluster", 503),
            ("/api/v1/metrics", 503),
            ("/api/v1/metrics/history", 200),
        ] {
            assert_eq!(request(router(Pending), "GET", path).await.status(), status);
        }
    }

    #[tokio::test]
    async fn project_routes_use_the_same_snapshot() {
        struct Snapshot(Projects);
        impl InventoryProvider for Snapshot {
            fn cluster(&self) -> Option<ClusterSummary> {
                Some(ClusterSummary {
                    name: "test".into(),
                    mode: Mode::Kubernetes,
                    nodes: NodeCounts {
                        total: 0,
                        ready: 0,
                        items: vec![],
                    },
                    projects: self.0.clone(),
                    namespaces: None,
                    workloads: None,
                    observed_at: None,
                    stale: false,
                    synchronization: Default::default(),
                })
            }
        }
        for (projects, status) in [(Projects::Forbidden, 403), (Projects::Unavailable, 503)] {
            let app = router(Snapshot(projects));
            for path in ["/api/v1/projects", "/api/v1/projects/team"] {
                assert_eq!(request(app.clone(), "GET", path).await.status(), status);
            }
            assert_eq!(request(app, "GET", "/api/v1/cluster").await.status(), 200);
        }
        let app = router(Snapshot(Projects::Ready {
            items: vec![Project {
                namespace: "team".into(),
                display_name: "Team".into(),
                system: false,
                phase: None,
            }],
        }));
        assert_eq!(
            request(app.clone(), "GET", "/api/v1/projects")
                .await
                .status(),
            200
        );
        let response = request(app.clone(), "GET", "/api/v1/projects/team").await;
        assert_eq!(response.status(), 200);
        let body = to_bytes(response.into_body(), 4096).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap()["displayName"],
            json!("Team")
        );
        assert_eq!(
            request(app, "GET", "/api/v1/projects/missing")
                .await
                .status(),
            404
        );
    }

    #[tokio::test]
    async fn no_write_or_sensitive_routes() {
        for path in [
            "/healthz",
            "/readyz",
            "/api/v1/cluster",
            "/api/v1/metrics",
            "/api/v1/metrics/history",
            "/api/v1/projects",
            "/api/v1/projects/team",
            "/api/v1/projects/team/workloads",
            "/api/v1/workloads/team/Deployment/app",
            "/api/v1/pods/team/app",
        ] {
            for method in ["POST", "PUT", "PATCH", "DELETE"] {
                assert_eq!(request(router(Pending), method, path).await.status(), 405);
            }
        }
        for path in [
            "/api/v1/secrets",
            "/api/v1/pods/default/demo/exec",
            "/api/v1/proxy",
        ] {
            assert_eq!(request(router(Pending), "GET", path).await.status(), 404);
        }
    }
}
