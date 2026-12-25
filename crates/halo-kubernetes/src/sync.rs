//! Independent list/watch loops. Only normalized records survive an event.
use super::{Kubernetes, inventory, set_projects, workloads};
use futures_util::StreamExt;
use halo_core::{ClusterSummary, NodeInfo, Project, Projects, SyncState, Workload, Workloads};
use http::{Request, Uri};
use kube::{Client, api::WatchEvent};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};
use tokio::{
    sync::watch,
    time::{Instant, sleep, timeout},
};

type Source = (&'static str, &'static str);
const NODES: Source = ("Node", "/api/v1/nodes?limit=500");
const NAMESPACES: Source = ("Namespace", "/api/v1/namespaces?limit=500");
const WATCH: &str = "watch=true&allowWatchBookmarks=true&timeoutSeconds=120&resourceVersion=";
const IO: Duration = Duration::from_secs(10);

fn sources() -> impl Iterator<Item = Source> {
    [NODES, NAMESPACES]
        .into_iter()
        .chain(workloads::COLLECTIONS)
}
fn valid_version(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 256
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
}
pub(super) fn allowed(uri: &Uri) -> bool {
    uri.scheme().is_none()
        && uri.authority().is_none()
        && sources().any(|(_, path)| uri.path() == path.split_once('?').unwrap().0)
        && uri
            .query()
            .is_some_and(|q| q == "limit=500" || q.strip_prefix(WATCH).is_some_and(valid_version))
}

#[derive(Deserialize)]
struct Page {
    metadata: Meta,
    items: Vec<Value>,
}
#[derive(Deserialize)]
struct Meta {
    #[serde(rename = "resourceVersion")]
    version: Option<String>,
    r#continue: Option<String>,
}

enum Record {
    Node(NodeInfo),
    Namespace(Project),
    Workload(Workload),
}
type Cache = BTreeMap<String, Record>;

fn decode(kind: &str, value: Value) -> Option<Record> {
    match kind {
        "Node" => inventory::normalize(serde_json::from_value(value).ok()?)
            .ok()
            .map(Record::Node),
        "Namespace" => {
            inventory::project(serde_json::from_value(value).ok()?).map(Record::Namespace)
        }
        _ => workloads::normalize(kind, serde_json::from_value(value).ok()?).map(Record::Workload),
    }
}

fn apply(cache: &mut Cache, kind: &str, value: Value, deleted: bool) -> Option<()> {
    let meta = &value["metadata"];
    let name = meta["name"].as_str()?;
    if name.is_empty() {
        return None;
    }
    let key = format!(
        "{}/{}",
        meta["namespace"].as_str().unwrap_or_default(),
        name
    );
    if deleted {
        if let Some(Record::Workload(previous)) = cache.get(&key)
            && meta["uid"].as_str() != Some(&previous.uid)
        {
            return Some(());
        }
        cache.remove(&key);
    } else {
        if cache.len() >= 500 && !cache.contains_key(&key) {
            return None;
        }
        cache.insert(key, decode(kind, value)?);
    }
    Some(())
}

async fn list(client: &Client, (kind, path): Source) -> Result<(Cache, String), SyncState> {
    let req = Request::get(path).body(vec![]).unwrap();
    let page = match timeout(IO, client.request::<Page>(req)).await {
        Ok(Ok(page)) => page,
        Ok(Err(kube::Error::Api(e))) if e.code == 403 => return Err(SyncState::Forbidden),
        _ => return Err(SyncState::Unavailable),
    };
    if page.metadata.r#continue.is_some_and(|v| !v.is_empty()) || page.items.len() > 500 {
        return Err(SyncState::Unavailable);
    }
    let mut cache = Cache::new();
    for value in page.items {
        apply(&mut cache, kind, value, false).ok_or(SyncState::Unavailable)?;
    }
    Ok((cache, page.metadata.version.unwrap_or_default()))
}

fn publish(s: &mut ClusterSummary, kind: &str, cache: &Cache, state: SyncState) {
    s.synchronization.insert(kind.into(), state);
    let failed = matches!(state, SyncState::Forbidden | SyncState::Unavailable);
    match kind {
        "Node" => {
            s.stale = failed;
            if !failed {
                let items = cache
                    .values()
                    .filter_map(|v| {
                        if let Record::Node(n) = v {
                            Some(n.clone())
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>();
                s.nodes.total = items.len();
                s.nodes.ready = items.iter().filter(|n| n.ready == Some(true)).count();
                s.nodes.items = items;
                s.observed_at = Some(jiff::Timestamp::now().to_string());
            }
        }
        "Namespace" => set_projects(
            s,
            match state {
                SyncState::Forbidden => Projects::Forbidden,
                SyncState::Unavailable => Projects::Unavailable,
                _ => Projects::Ready {
                    items: cache
                        .values()
                        .filter_map(|v| {
                            if let Record::Namespace(n) = v {
                                Some(n.clone())
                            } else {
                                None
                            }
                        })
                        .collect(),
                },
            },
        ),
        _ => {
            let data = s.workloads.get_or_insert_with(|| Workloads {
                items: vec![],
                forbidden: vec![],
                unavailable: vec![],
            });
            data.items.retain(|i| i.kind != kind);
            data.forbidden.retain(|k| k != kind);
            data.unavailable.retain(|k| k != kind);
            match state {
                SyncState::Forbidden => data.forbidden.push(kind.into()),
                SyncState::Unavailable => data.unavailable.push(kind.into()),
                _ => data.items.extend(cache.values().filter_map(|v| {
                    if let Record::Workload(w) = v {
                        Some(w.clone())
                    } else {
                        None
                    }
                })),
            }
            data.forbidden.sort();
            data.unavailable.sort();
            data.items.sort_by(|a, b| {
                (&a.namespace, &a.kind, &a.name).cmp(&(&b.namespace, &b.kind, &b.name))
            });
            workloads::resolve_owners(&mut data.items);
        }
    }
}

type Sender = watch::Sender<ClusterSummary>;

pub(super) async fn start(client: Client, name: String) -> Result<Kubernetes, &'static str> {
    let mut initial = inventory::snapshot(&name, vec![])?;
    let mut tasks = tokio::task::JoinSet::new();
    for source in sources() {
        let client = client.clone();
        tasks.spawn(async move { (source, list(&client, source).await) });
    }
    let mut seeds = vec![];
    while let Some(task) = tasks.join_next().await {
        let (source, result) = task.map_err(|_| "inventory initialization failed")?;
        let (cache, version, state) = match result {
            Ok((cache, v)) => (cache, v, SyncState::Connecting),
            Err(_) if source == NODES => return Err("Kubernetes node list failed"),
            Err(state) => (Cache::new(), String::new(), state),
        };
        publish(&mut initial, source.0, &cache, state);
        seeds.push((source, cache, version));
    }
    let (tx, current) = watch::channel(initial);
    for (source, cache, version) in seeds {
        let tx = tx.clone();
        let client = client.clone();
        tokio::spawn(async move {
            tokio::select! {
                _=tx.closed()=>{},
                _=run(&client,&tx,source,cache,version)=>{},
            }
        });
    }
    Ok(Kubernetes {
        client,
        current,
        metrics: None,
    })
}

enum End {
    Denied,
    Relist,
    Reconnect,
}

async fn stream(
    client: &Client,
    tx: &Sender,
    (kind, path): Source,
    cache: &mut Cache,
    rv: &mut String,
) -> End {
    let path = path.split_once('?').unwrap().0;
    let req = Request::get(format!("{path}?{WATCH}{rv}"))
        .body(vec![])
        .unwrap();
    let events = match timeout(IO, client.request_events::<Value>(req)).await {
        Ok(Ok(events)) => events,
        Ok(Err(kube::Error::Api(e))) if e.code == 403 => return End::Denied,
        _ => return End::Relist,
    };
    tx.send_modify(|s| {
        if kind == "Node" {
            s.stale = false;
        }
        s.synchronization.insert(kind.into(), SyncState::Watching);
    });
    tokio::pin!(events);
    while let Some(event) = events.next().await {
        let (value, deleted) = match event {
            Ok(WatchEvent::Added(v) | WatchEvent::Modified(v)) => (v, false),
            Ok(WatchEvent::Deleted(v)) => (v, true),
            Ok(WatchEvent::Bookmark(b)) => {
                if !valid_version(&b.metadata.resource_version) {
                    return End::Relist;
                }
                *rv = b.metadata.resource_version;
                continue;
            }
            Ok(WatchEvent::Error(e)) if e.code == 403 => return End::Denied,
            _ => return End::Relist,
        };
        let Some(version) = value["metadata"]["resourceVersion"]
            .as_str()
            .filter(|v| valid_version(v))
            .map(str::to_owned)
        else {
            return End::Relist;
        };
        if apply(cache, kind, value, deleted).is_none() {
            return End::Relist;
        }
        *rv = version;
        tx.send_modify(|s| publish(s, kind, cache, SyncState::Watching));
    }
    End::Reconnect
}

async fn run(client: &Client, tx: &Sender, source: Source, mut cache: Cache, mut rv: String) {
    let kind = source.0;
    let mut delay = 1;
    loop {
        let started = Instant::now();
        let end = if valid_version(&rv) {
            timeout(
                Duration::from_secs(135),
                stream(client, tx, source, &mut cache, &mut rv),
            )
            .await
            .unwrap_or(End::Relist)
        } else {
            End::Denied
        };
        if started.elapsed() >= Duration::from_secs(30) {
            delay = 1;
        }
        if matches!(end, End::Reconnect) && started.elapsed() >= Duration::from_secs(110) {
            // Normal server-side watch rotation. Resume at the last event or bookmark.
            continue;
        }
        if matches!(end, End::Denied) {
            tx.send_if_modified(|s| {
                let state = s.synchronization.get_mut(kind).unwrap();
                if matches!(
                    state,
                    SyncState::Connecting | SyncState::Watching | SyncState::Reconnecting
                ) {
                    *state = SyncState::Polling;
                    true
                } else {
                    false
                }
            });
            if started.elapsed() < Duration::from_secs(1) && !rv.is_empty() && delay > 1 {
                // A denied reconnect must refresh the last snapshot before polling.
                delay = 1;
            } else {
                sleep(Duration::from_secs(30)).await;
            }
        } else {
            tx.send_modify(|s| {
                if kind == "Node" {
                    s.stale = true;
                }
                s.synchronization
                    .insert(kind.into(), SyncState::Reconnecting);
            });
            sleep(Duration::from_secs(delay)).await;
            delay = (delay * 2).min(30);
            if matches!(end, End::Reconnect) && delay < 8 {
                continue;
            }
        }
        match list(client, source).await {
            Ok((new, version)) => {
                cache = new;
                rv = version;
                tx.send_modify(|s| publish(s, kind, &cache, SyncState::Connecting));
            }
            Err(state) => {
                rv.clear();
                cache.clear();
                tx.send_modify(|s| publish(s, kind, &cache, state));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::allow_read;
    use http::Response;
    use kube::client::{Body, ClientBuilder};
    use std::sync::{Arc, Mutex};
    use tower::{filter::FilterLayer, service_fn};

    fn scripted(replies: Vec<(u16, &'static str)>) -> (Client, Arc<Mutex<Vec<String>>>) {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = requests.clone();
        let mut replies = replies.into_iter();
        let service = service_fn(move |request: Request<Body>| {
            log.lock().unwrap().push(request.uri().to_string());
            let next = replies.next();
            async move {
                let Some((status, body)) = next else {
                    return std::future::pending().await;
                };
                Response::builder()
                    .status(status)
                    .body(Body::from(body.as_bytes().to_vec()))
            }
        });
        (
            ClientBuilder::new(service, "default")
                .with_layer(&FilterLayer::new(allow_read))
                .build(),
            requests,
        )
    }

    fn channel() -> (Sender, watch::Receiver<ClusterSummary>) {
        let mut s = inventory::snapshot("test", vec![]).unwrap();
        publish(&mut s, "Node", &Cache::new(), SyncState::Connecting);
        watch::channel(s)
    }

    #[test]
    fn watch_guard_rejects_writes_and_extra_parameters() {
        for (_, path) in sources() {
            let path = format!("{}?{WATCH}123", path.split_once('?').unwrap().0);
            assert!(allowed(&path.parse().unwrap()));
            assert!(allow_read(Request::post(&path).body(Body::empty()).unwrap()).is_err());
            assert!(!allowed(&format!("{path}&proxy=true").parse().unwrap()));
        }
        assert!(!allowed(
            &format!("/api/v1/secrets?{WATCH}123").parse().unwrap()
        ));
    }

    #[tokio::test]
    async fn adds_modifies_deletes_and_tracks_bookmarks() {
        let (client, _) = scripted(vec![(
            200,
            r#"{"type":"ADDED","object":{"metadata":{"name":"a","resourceVersion":"2"}}}
{"type":"ADDED","object":{"metadata":{"name":"b","resourceVersion":"3"}}}
{"type":"MODIFIED","object":{"metadata":{"name":"a","resourceVersion":"4"},"status":{"conditions":[{"type":"Ready","status":"True"}]}}}
{"type":"DELETED","object":{"metadata":{"name":"b","resourceVersion":"5"}}}
{"type":"BOOKMARK","object":{"apiVersion":"v1","kind":"Node","metadata":{"resourceVersion":"6"}}}
"#,
        )]);
        let (tx, rx) = channel();
        let mut cache = Cache::new();
        let mut rv = "1".to_string();
        assert!(matches!(
            stream(&client, &tx, NODES, &mut cache, &mut rv).await,
            End::Reconnect
        ));
        assert_eq!(rv, "6");
        let s = rx.borrow();
        assert_eq!((s.nodes.total, s.nodes.ready), (1, 1));
        assert_eq!(s.nodes.items[0].name, "a");
    }

    #[tokio::test(start_paused = true)]
    async fn resumes_after_eof_and_relists_on_expired_version() {
        let (client, log) = scripted(vec![
            (
                200,
                r#"{"type":"ADDED","object":{"metadata":{"name":"old","resourceVersion":"2"}}}"#,
            ),
            (
                200,
                r#"{"type":"ERROR","object":{"status":"Failure","code":410,"reason":"Expired","message":"expired"}}"#,
            ),
            (
                200,
                r#"{"metadata":{"resourceVersion":"9"},"items":[{"metadata":{"name":"new"}}]}"#,
            ),
            (200, ""),
        ]);
        let (tx, rx) = channel();
        let result = timeout(
            Duration::from_secs(4),
            run(&client, &tx, NODES, Cache::new(), "1".into()),
        )
        .await;
        assert!(result.is_err());
        assert_eq!(
            *log.lock().unwrap(),
            vec![
                format!("/api/v1/nodes?{WATCH}1"),
                format!("/api/v1/nodes?{WATCH}2"),
                NODES.1.into(),
                format!("/api/v1/nodes?{WATCH}9")
            ]
        );
        assert_eq!(rx.borrow().nodes.total, 1);
        assert_eq!(rx.borrow().nodes.items[0].name, "new");
    }

    #[tokio::test(start_paused = true)]
    async fn forbidden_watch_polls_then_retries_from_new_list_version() {
        let (client, log) = scripted(vec![
            (
                403,
                r#"{"status":"Failure","code":403,"reason":"Forbidden","message":"denied"}"#,
            ),
            (200, r#"{"metadata":{"resourceVersion":"7"},"items":[]}"#),
            (
                200,
                r#"{"type":"ADDED","object":{"metadata":{"name":"recovered","resourceVersion":"8"}}}"#,
            ),
        ]);
        let (tx, rx) = channel();
        let run = run(&client, &tx, NODES, Cache::new(), "1".into());
        tokio::pin!(run);
        assert!(timeout(Duration::from_secs(29), &mut run).await.is_err());
        assert_eq!(rx.borrow().synchronization["Node"], SyncState::Polling);
        assert_eq!(log.lock().unwrap().len(), 1);
        assert!(
            timeout(Duration::from_millis(1500), &mut run)
                .await
                .is_err()
        );
        assert_eq!(rx.borrow().nodes.items[0].name, "recovered");
        assert!(log.lock().unwrap()[2].ends_with("resourceVersion=7"));
    }
}
