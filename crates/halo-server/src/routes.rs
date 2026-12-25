use axum::{Json, Router, extract::State, http::StatusCode, routing::get};
use halo_core::{ClusterSummary, InventoryProvider};
use std::sync::Arc;

type Inventory = Arc<dyn InventoryProvider>;

pub fn router(provider: impl InventoryProvider + 'static) -> Router {
    Router::new()
        .route("/healthz", get(async || "ok"))
        .route("/readyz", get(ready))
        .route("/api/v1/cluster", get(cluster))
        .with_state(Arc::new(provider) as Inventory)
}

async fn ready(State(provider): State<Inventory>) -> StatusCode {
    if provider.cluster().is_some() {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockInventory;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
        response::Response,
    };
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
        ] {
            assert_eq!(request(router(Pending), "GET", path).await.status(), status);
        }
    }

    #[tokio::test]
    async fn mock_inventory_is_ready_and_deterministic() {
        let app = router(MockInventory);
        assert_eq!(request(app.clone(), "GET", "/readyz").await.status(), 200);
        for _ in 0..2 {
            let response = request(app.clone(), "GET", "/api/v1/cluster").await;
            assert_eq!(response.status(), 200);
            assert_eq!(response.headers()["content-type"], "application/json");
            let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
                json!({
                    "name":"halo-demo","mode":"mock","nodes":{"total":2,"ready":2},
                    "namespaces":6,"workloads":{"total":12,"healthy":11,"degraded":1},
                    "observedAt":null,"stale":false
                })
            );
        }
    }

    #[tokio::test]
    async fn no_write_or_sensitive_routes() {
        for path in ["/healthz", "/readyz", "/api/v1/cluster"] {
            for method in ["POST", "PUT", "PATCH", "DELETE"] {
                assert_eq!(
                    request(router(MockInventory), method, path).await.status(),
                    405
                );
            }
        }
        for path in [
            "/api/v1/secrets",
            "/api/v1/pods/default/demo/exec",
            "/api/v1/proxy",
        ] {
            assert_eq!(
                request(router(MockInventory), "GET", path).await.status(),
                404
            );
        }
    }
}
