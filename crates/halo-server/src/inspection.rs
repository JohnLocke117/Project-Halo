use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
    routing::get,
};
use futures_util::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, stream};
use halo_kubernetes::{Inspector, LogOptions, ReadError};
use serde::Deserialize;
use serde_json::json;
use std::{convert::Infallible, sync::Arc, time::Duration};
use subtle::ConstantTimeEq;
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::{Instant, timeout, timeout_at},
};

#[derive(Clone)]
struct Access {
    key: Option<Arc<str>>,
    slots: Arc<Semaphore>,
}
impl Access {
    fn load() -> Result<Self, &'static str> {
        let key = std::env::var_os("HALO_INSPECTION_KEY_FILE")
            .map(|path| {
                let file =
                    std::fs::File::open(path).map_err(|_| "cannot open inspection key file")?;
                let meta = file.metadata().map_err(|_| "cannot inspect key file")?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if meta.permissions().mode() & 0o077 != 0 {
                        return Err("inspection key file must be private");
                    }
                }
                if !meta.is_file() || meta.len() > 128 {
                    return Err("invalid inspection key file");
                }
                let text =
                    std::io::read_to_string(file).map_err(|_| "cannot read inspection key file")?;
                let key = text.trim();
                if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err("expected 64 hex characters for inspection key");
                }
                Ok(Arc::from(key))
            })
            .transpose()?;
        Ok(Self {
            key,
            slots: Arc::new(Semaphore::new(4)),
        })
    }
    fn acquire(&self, headers: &HeaderMap) -> Result<OwnedSemaphorePermit, Failure> {
        let key = self
            .key
            .as_ref()
            .ok_or(Failure(503, "inspection_disabled"))?;
        let bearer = headers
            .get(header::AUTHORIZATION)
            .and_then(|s| s.as_bytes().strip_prefix(b"Bearer "))
            .unwrap_or_default();
        if !bool::from(key.as_bytes().ct_eq(bearer)) {
            return Err(Failure(401, "inspection_key_required"));
        }
        self.slots
            .clone()
            .try_acquire_owned()
            .map_err(|_| Failure(429, "inspection_busy"))
    }
}
struct Failure(u16, &'static str);
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (
            StatusCode::from_u16(self.0).unwrap(),
            Json(json!({"error":self.1})),
        )
            .into_response()
    }
}
impl From<ReadError> for Failure {
    fn from(e: ReadError) -> Self {
        match e {
            ReadError::Forbidden => Self(403, "kubernetes_forbidden"),
            ReadError::Missing => Self(404, "resource_missing"),
            ReadError::Unavailable => Self(503, "inspection_unavailable"),
            ReadError::Timeout => Self(504, "read_timeout"),
            ReadError::PreviousUnavailable => Self(400, "previous_log_unavailable"),
            ReadError::Invalid => Self(400, "invalid_selection"),
        }
    }
}
type Context = (Inspector, Access);

pub fn router(inspector: Inspector) -> Result<Router, &'static str> {
    Ok(Router::new()
        .route("/api/v1/projects/{namespace}/events", get(events))
        .route("/api/v1/pods/{namespace}/{name}/logs", get(logs))
        .route("/api/v1/pods/{namespace}/{name}/logs/stream", get(follow))
        .layer(axum::middleware::map_response(
            |mut r: Response| async move {
                r.headers_mut().insert(
                    header::CACHE_CONTROL,
                    header::HeaderValue::from_static("no-store"),
                );
                r.headers_mut().insert(
                    "x-content-type-options",
                    header::HeaderValue::from_static("nosniff"),
                );
                r
            },
        ))
        .with_state((inspector, Access::load()?)))
}

async fn events(
    State((inspector, access)): State<Context>,
    Path(ns): Path<String>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, Failure> {
    let _permit = access.acquire(&headers)?;
    Ok(Json(inspector.events(&ns).await?))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    container: String,
    tail: Option<u16>,
    previous: Option<bool>,
}
impl Options {
    fn select(self, follow: bool) -> LogOptions {
        LogOptions {
            container: self.container,
            tail: self.tail.unwrap_or(100),
            previous: self.previous.unwrap_or(false),
            follow,
        }
    }
}

async fn logs(
    State((inspector, access)): State<Context>,
    Path((ns, pod)): Path<(String, String)>,
    headers: HeaderMap,
    Query(options): Query<Options>,
) -> Result<impl IntoResponse, Failure> {
    let _permit = access.acquire(&headers)?;
    let mut reader = inspector.logs(&ns, &pod, options.select(false)).await?;
    let mut data = Vec::new();
    timeout(Duration::from_secs(10), reader.read_to_end(&mut data))
        .await
        .map_err(|_| ReadError::Timeout)?
        .map_err(|_| ReadError::Unavailable)?;
    Ok(Json(
        json!({"text":String::from_utf8_lossy(&data),"truncated":data.len()>=65536}),
    ))
}
async fn follow(
    State((inspector, access)): State<Context>,
    Path((ns, pod)): Path<(String, String)>,
    headers: HeaderMap,
    Query(options): Query<Options>,
) -> Result<Response, Failure> {
    let permit = access.acquire(&headers)?;
    let reader = inspector.logs(&ns, &pod, options.select(true)).await?;
    Ok(stream_logs(reader, permit))
}
fn stream_logs(
    reader: impl AsyncBufRead + Unpin + Send + 'static,
    permit: OwnedSemaphorePermit,
) -> Response {
    let deadline = Instant::now() + Duration::from_secs(60);
    // Dropping the HTTP response cancels the upstream read and releases its slot.
    let stream = stream::unfold(Some((reader, permit, 0usize)), move |state| async move {
        let (mut reader, permit, used) = state?;
        let mut line = Vec::new();
        let result = timeout_at(deadline, reader.read_until(b'\n', &mut line)).await;
        let end = match result {
            Err(_) => "timeout",
            Ok(Err(_)) => "interrupted",
            Ok(Ok(0)) if used >= 65536 => "limit",
            Ok(Ok(0)) => "complete",
            Ok(Ok(n)) => {
                let event = Event::default()
                    .event("line")
                    .json_data(String::from_utf8_lossy(&line))
                    .unwrap();
                return Some((Ok::<_, Infallible>(event), Some((reader, permit, used + n))));
            }
        };
        Some((Ok(Event::default().event("end").data(end)), None))
    });
    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use futures_util::{TryStreamExt, io::Cursor};

    #[test]
    fn fails_closed_and_bounds_concurrency() {
        let mut access = Access {
            key: None,
            slots: Arc::new(Semaphore::new(1)),
        };
        let mut headers = HeaderMap::new();
        assert!(matches!(access.acquire(&headers), Err(Failure(503, _))));
        access.key = Some(Arc::from("key"));
        for value in ["Bearer other", "Basic key", "key"] {
            headers.insert(header::AUTHORIZATION, value.parse().unwrap());
            assert!(matches!(access.acquire(&headers), Err(Failure(401, _))));
        }
        headers.insert(header::AUTHORIZATION, "Bearer key".parse().unwrap());
        let permit = access.acquire(&headers).ok().unwrap();
        assert!(matches!(access.acquire(&headers), Err(Failure(429, _))));
        drop(permit);
        assert!(access.acquire(&headers).is_ok());
    }

    #[tokio::test]
    async fn sse_escapes_untrusted_lines_and_signals_end() {
        let slots = Arc::new(Semaphore::new(1));
        let r = stream_logs(
            Cursor::new(b"hello\nevent: end\r\n"),
            slots.clone().try_acquire_owned().unwrap(),
        );
        let text =
            String::from_utf8(to_bytes(r.into_body(), 1024).await.unwrap().to_vec()).unwrap();
        assert!(text.contains("data: \"hello\\n\""));
        assert_eq!(text.matches("event: end\n").count(), 1);
        assert!(text.contains("data: complete"));
        assert_eq!(slots.available_permits(), 1);
    }
    #[tokio::test(start_paused = true)]
    async fn cancellation_and_deadline_release_slots() {
        let slots = Arc::new(Semaphore::new(1));
        let open = || {
            stream_logs(
                stream::pending::<Result<Vec<u8>, std::io::Error>>().into_async_read(),
                slots.clone().try_acquire_owned().unwrap(),
            )
        };
        let response = open();
        assert_eq!(slots.available_permits(), 0);
        drop(response);
        assert_eq!(slots.available_permits(), 1);
        let body = to_bytes(open().into_body(), 1024).await.unwrap();
        assert!(String::from_utf8_lossy(&body).contains("data: timeout"));
        assert_eq!(slots.available_permits(), 1);
    }
}
