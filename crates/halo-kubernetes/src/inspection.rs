//! Only namespace events and a selected, inventoried pod's container log.
use futures_util::{AsyncBufRead, AsyncReadExt};
use halo_core::{ClusterEvent, ClusterSummary, Projects, RecentEvents, SyncState};
use http::{Request, Uri};
use kube::Client;
use serde::Deserialize;
use tokio::{
    sync::watch,
    time::{Duration, timeout},
};

#[derive(Debug, PartialEq, Eq)]
pub enum ReadError {
    Invalid,
    Missing,
    Forbidden,
    Unavailable,
    Timeout,
    PreviousUnavailable,
}
pub struct LogOptions {
    pub container: String,
    pub tail: u16,
    pub previous: bool,
    pub follow: bool,
}
const BYTES: u64 = 65536;
const WAIT: Duration = Duration::from_secs(10);

fn label(s: &str) -> bool {
    let plain = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    (1..=63).contains(&s.len())
        && plain(s.as_bytes()[0])
        && plain(s.as_bytes()[s.len() - 1])
        && s.bytes().all(|b| plain(b) || b == b'-')
}
fn pod_name(s: &str) -> bool {
    s.len() <= 253 && s.split('.').all(label)
}
fn valid(tail: u16, previous: bool, follow: bool) -> bool {
    (1..=500).contains(&tail) && !(previous && follow)
}

pub(super) fn allowed(uri: &Uri) -> bool {
    if uri.scheme().is_some() || uri.authority().is_some() {
        return false;
    }
    let parts: Vec<_> = uri.path().split('/').collect();
    match parts.as_slice() {
        ["", "api", "v1", "namespaces", ns, "events"] => {
            label(ns) && uri.query() == Some("limit=500")
        }
        ["", "api", "v1", "namespaces", ns, "pods", pod, "log"] if label(ns) && pod_name(pod) => {
            let Some(q) = uri.query() else { return false };
            let fields: Vec<_> = q.split('&').collect();
            let [
                container,
                tail,
                "limitBytes=65536",
                "timestamps=true",
                previous,
                follow,
            ] = fields.as_slice()
            else {
                return false;
            };
            let Some(n) = tail
                .strip_prefix("tailLines=")
                .and_then(|s| s.parse::<u16>().ok())
            else {
                return false;
            };
            container.strip_prefix("container=").is_some_and(label)
                && matches!(*previous, "previous=true" | "previous=false")
                && matches!(*follow, "follow=true" | "follow=false")
                && valid(n, *previous == "previous=true", *follow == "follow=true")
        }
        _ => false,
    }
}
fn map_error(err: kube::Error) -> ReadError {
    match err {
        kube::Error::Api(e) => match e.code {
            403 => ReadError::Forbidden,
            404 => ReadError::Missing,
            400 => ReadError::Invalid,
            _ => ReadError::Unavailable,
        },
        _ => ReadError::Unavailable,
    }
}
#[derive(Clone)]
pub struct Inspector {
    client: Client,
    inventory: watch::Receiver<ClusterSummary>,
}
impl Inspector {
    pub(super) fn new(client: Client, inventory: watch::Receiver<ClusterSummary>) -> Self {
        Self { client, inventory }
    }
    fn check(&self, ns: &str, pod: Option<(&str, &str)>) -> Result<(), ReadError> {
        if !label(ns) {
            return Err(ReadError::Invalid);
        }
        let inv = self.inventory.borrow();
        let ready = |k: &str| {
            matches!(
                inv.synchronization.get(k),
                Some(SyncState::Watching | SyncState::Polling)
            )
        };
        if inv.stale || !ready("Namespace") {
            return Err(ReadError::Unavailable);
        }
        let Projects::Ready { items } = &inv.projects else {
            return Err(ReadError::Unavailable);
        };
        if !items.iter().any(|p| p.namespace == ns) {
            return Err(ReadError::Missing);
        }
        if let Some((name, container)) = pod {
            if !pod_name(name) || !label(container) {
                return Err(ReadError::Invalid);
            }
            if !ready("Pod") {
                return Err(ReadError::Unavailable);
            }
            if !inv.workloads.as_ref().is_some_and(|w| {
                w.items.iter().any(|p| {
                    p.kind == "Pod"
                        && p.namespace == ns
                        && p.name == name
                        && p.containers.iter().any(|c| c.name == container)
                })
            }) {
                return Err(ReadError::Missing);
            }
        }
        Ok(())
    }
    pub async fn logs(
        &self,
        ns: &str,
        pod: &str,
        options: LogOptions,
    ) -> Result<impl AsyncBufRead + Unpin + Send + use<>, ReadError> {
        let LogOptions {
            container,
            tail,
            previous,
            follow,
        } = options;
        if !valid(tail, previous, follow) {
            return Err(ReadError::Invalid);
        }
        self.check(ns, Some((pod, &container)))?;
        let url = format!(
            "/api/v1/namespaces/{ns}/pods/{pod}/log?container={container}&tailLines={tail}&limitBytes={BYTES}&timestamps=true&previous={previous}&follow={follow}"
        );
        let request = Request::get(url)
            .body(vec![])
            .map_err(|_| ReadError::Invalid)?;
        let reader = timeout(WAIT, self.client.request_stream(request))
            .await
            .map_err(|_| ReadError::Timeout)?
            .map_err(|e| match map_error(e) {
                ReadError::Invalid if previous => ReadError::PreviousUnavailable,
                other => other,
            })?;
        Ok(reader.take(BYTES))
    }
    pub async fn events(&self, ns: &str) -> Result<RecentEvents, ReadError> {
        self.check(ns, None)?;
        let request = Request::get(format!("/api/v1/namespaces/{ns}/events?limit=500"))
            .body(vec![])
            .map_err(|_| ReadError::Invalid)?;
        let page = timeout(WAIT, self.client.request::<Page>(request))
            .await
            .map_err(|_| ReadError::Timeout)?
            .map_err(map_error)?;
        Ok(page.normalize())
    }
}

#[derive(Deserialize)]
struct Page {
    metadata: Metadata,
    items: Vec<Event>,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    r#continue: Option<String>,
    uid: Option<String>,
    creation_timestamp: Option<jiff::Timestamp>,
    name: Option<String>,
    kind: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    metadata: Metadata,
    involved_object: Metadata,
    r#type: Option<String>,
    reason: Option<String>,
    message: Option<String>,
    count: Option<i32>,
    last_timestamp: Option<jiff::Timestamp>,
    event_time: Option<jiff::Timestamp>,
    series: Option<Series>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Series {
    last_observed_time: jiff::Timestamp,
    count: i32,
}
impl Event {
    fn time(&self) -> Option<jiff::Timestamp> {
        self.series
            .as_ref()
            .map(|s| s.last_observed_time)
            .or(self.last_timestamp)
            .or(self.event_time)
            .or(self.metadata.creation_timestamp)
    }
}
impl Page {
    fn normalize(mut self) -> RecentEvents {
        let truncated =
            self.items.len() > 100 || self.metadata.r#continue.is_some_and(|s| !s.is_empty());
        self.items.sort_by_key(|e| std::cmp::Reverse(e.time()));
        let items = self
            .items
            .into_iter()
            .take(100)
            .map(|e| ClusterEvent {
                last_seen: e.time().map(|t| t.to_string()),
                uid: e.metadata.uid.unwrap_or_default(),
                object_uid: e.involved_object.uid,
                name: e.involved_object.name.unwrap_or_default(),
                kind: e.involved_object.kind.unwrap_or_default(),
                level: e.r#type.unwrap_or_default(),
                reason: e.reason.unwrap_or_default(),
                message: e.message.unwrap_or_default().chars().take(2048).collect(),
                count: e.series.map(|s| s.count).or(e.count).unwrap_or(1),
            })
            .collect();
        RecentEvents { items, truncated }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{allow_read, inventory, workloads};
    use halo_core::{Project, Workloads};
    use kube::client::{Body, ClientBuilder};
    use serde_json::json;
    use tower::{filter::FilterLayer, service_fn};

    fn fixture() -> Inspector {
        let mut inv = inventory::snapshot("test", vec![]).unwrap();
        inv.projects = Projects::Ready {
            items: vec![Project {
                namespace: "team".into(),
                display_name: "Team".into(),
                phase: None,
                system: false,
            }],
        };
        let pod=workloads::normalize("Pod",serde_json::from_value(json!({"metadata":{"namespace":"team","uid":"uid","name":"p.1"},"spec":{"containers":[{"name":"app"}]}})).unwrap()).unwrap();
        inv.workloads = Some(Workloads {
            items: vec![pod],
            forbidden: vec![],
            unavailable: vec![],
        });
        for kind in ["Namespace", "Pod"] {
            inv.synchronization
                .insert(kind.to_owned(), SyncState::Watching);
        }
        let transport = service_fn(|req: Request<Body>| async move {
            assert_eq!(req.method(), http::Method::GET);
            let body=match req.uri().path(){
                "/api/v1/namespaces/team/events"=>json!({"metadata":{"continue":"more"},"items":[
                    {"metadata":{"uid":"older","annotations":{"private":"never"}},"involvedObject":{"kind":"Deployment","name":"web"},"lastTimestamp":"2026-01-01T00:00:00Z","message":"older"},
                    {"metadata":{"uid":"newer"},"involvedObject":{"kind":"Pod","name":"p.1","uid":"uid"},"series":{"lastObservedTime":"2026-01-02T00:00:00Z","count":4},"type":"Warning","reason":"BackOff","message":"x".repeat(2500)}
                ]}).to_string(),
                "/api/v1/namespaces/team/pods/p.1/log"=>{
                    assert_eq!(req.uri().query(),Some("container=app&tailLines=25&limitBytes=65536&timestamps=true&previous=true&follow=false"));
                    "a".repeat(70000)
                },
                _=>panic!("unexpected target"),
            };
            http::Response::builder().body(Body::from(body.into_bytes()))
        });
        let client = ClientBuilder::new(transport, "default")
            .with_layer(&FilterLayer::new(allow_read))
            .build();
        Inspector::new(client, watch::channel(inv).1)
    }

    #[tokio::test]
    async fn log_selection_is_inventory_scoped_and_byte_bounded() {
        let source = fixture();
        let options = || LogOptions {
            container: "app".into(),
            tail: 25,
            previous: true,
            follow: false,
        };
        let mut bytes = vec![];
        source
            .logs("team", "p.1", options())
            .await
            .unwrap()
            .read_to_end(&mut bytes)
            .await
            .unwrap();
        assert_eq!(bytes.len(), 65536);
        for (ns, pod) in [
            ("team", "unknown"),
            ("team", ".."),
            ("other", "p.1"),
            ("team%2f", "p.1"),
        ] {
            assert!(source.logs(ns, pod, options()).await.is_err());
        }
        assert_eq!(
            source.check("team", Some(("p.1", "other"))),
            Err(ReadError::Missing)
        );
        assert!(
            source
                .logs(
                    "team",
                    "p.1",
                    LogOptions {
                        follow: true,
                        ..options()
                    }
                )
                .await
                .is_err()
        );
    }
    #[tokio::test]
    async fn recent_events_use_series_time_and_drop_raw_metadata() {
        let source = fixture();
        let events = source.events("team").await.unwrap();
        assert!(events.truncated);
        assert_eq!(events.items[0].count, 4);
        assert_eq!(events.items[0].message.len(), 2048);
        assert_eq!(events.items[0].object_uid.as_deref(), Some("uid"));
        assert!(!serde_json::to_string(&events).unwrap().contains("never"));
        assert!(source.events("absent").await.is_err());
    }
    #[test]
    fn inspection_filter_rejects_query_and_path_injection() {
        const LOG: &str = "/api/v1/namespaces/team/pods/p.1/log?container=app&tailLines=25&limitBytes=65536&timestamps=true&previous=false&follow=true";
        assert!(allowed(&LOG.parse().unwrap()));
        for path in [
            LOG.replace("25", "501"),
            LOG.replace("25", "0"),
            LOG.replace("app", "app%26follow=true"),
            LOG.replace("65536", "65537"),
            LOG.replace("/log?", "/exec?"),
            LOG.replace("p.1", ".."),
            LOG.replace("p.1", "p%2F1"),
            format!("{LOG}&extra=true"),
            format!("https://external.invalid{LOG}"),
            "/api/v1/namespaces/team/events?watch=true".into(),
        ] {
            assert!(!allowed(&path.parse().unwrap()), "{path}");
        }
        assert!(allow_read(Request::post(LOG).body(Body::empty()).unwrap()).is_err());
    }
}
