use super::{Item, Status};
use halo_core::Health::{self, *};

type Assessment = (Health, &'static str);

impl Status {
    fn condition(&self, kind: &str, value: &str) -> bool {
        self.conditions
            .iter()
            .any(|c| c.kind == kind && c.status == value)
    }
}

pub(super) fn derive(kind: &str, item: &Item) -> Assessment {
    let s = &item.status;
    let spec = &item.spec;
    if item.metadata.deletion_timestamp.is_some() {
        return (Progressing, "Terminating");
    }
    match kind {
        "Pod" => pod(s),
        "Job" if s.condition("Failed", "True") || s.condition("FailureTarget", "True") => {
            (Unavailable, "Job failed")
        }
        "Job" if s.condition("Complete", "True") => (Healthy, "Job completed"),
        "Job" | "CronJob" if spec.suspend == Some(true) || s.condition("Suspended", "True") => {
            (Suspended, "Execution suspended")
        }
        "Job" if s.start_time.is_some() || s.condition("SuccessCriteriaMet", "True") => {
            (Progressing, "Job in progress")
        }
        "CronJob"
            if s.last_schedule_time.is_some() && s.last_successful_time >= s.last_schedule_time =>
        {
            (Healthy, "Scheduled run succeeded")
        }
        "CronJob" if s.last_schedule_time.is_some() => (Unknown, "Latest run outcome unconfirmed"),
        "CronJob" => (Unknown, "No scheduled run observed"),
        "Deployment" | "StatefulSet" | "ReplicaSet" | "DaemonSet" => replicas(kind, item),
        _ => (Unknown, "No status observed"),
    }
}

fn replicas(kind: &str, item: &Item) -> Assessment {
    let s = &item.status;
    let desired = if kind == "DaemonSet" {
        s.desired_number_scheduled
    } else {
        item.spec.replicas
    };
    if item.spec.paused == Some(true) {
        return (Suspended, "Rollout paused");
    }
    if let (Some(generation), Some(observed)) = (item.metadata.generation, s.observed_generation)
        && observed < generation
    {
        return (Progressing, "Controller has not observed the latest change");
    }
    let Some(desired) = desired else {
        return (Unknown, "Desired count unavailable");
    };
    if desired == 0 {
        return if kind == "DaemonSet" {
            (Unknown, "No eligible nodes")
        } else {
            (Suspended, "Scaled to zero")
        };
    }
    let ready = s.ready_replicas.or(s.number_ready);
    let available = s.available_replicas.or(s.number_available);
    let failure = s.condition("ReplicaFailure", "True")
        || s.condition("Progressing", "False")
        || s.conditions.iter().any(|c| {
            c.kind == "Progressing" && c.reason.as_deref() == Some("ProgressDeadlineExceeded")
        });
    if failure {
        return if available.or(ready).unwrap_or(0) > 0 {
            (Degraded, "Controller reported a rollout failure")
        } else {
            (Unavailable, "Rollout failed with no available replicas")
        };
    }
    if s.condition("Available", "Unknown") || s.condition("Progressing", "Unknown") {
        return (Unknown, "Controller condition unknown");
    }
    let updating = s
        .updated_replicas
        .or(s.updated_number_scheduled)
        .is_some_and(|n| n < desired)
        || s.current_revision
            .as_ref()
            .zip(s.update_revision.as_ref())
            .is_some_and(|(a, b)| a != b)
        || s.conditions.iter().any(|c| {
            c.kind == "Progressing"
                && c.status == "True"
                && c.reason.as_deref() != Some("NewReplicaSetAvailable")
        });
    if updating {
        return (Progressing, "Rollout in progress");
    }
    if ready.is_none()
        && available.is_none()
        && s.replicas.is_none()
        && !s.condition("Available", "False")
    {
        return (Unknown, "Replica status unavailable");
    }
    if ready == Some(0) || available == Some(0) || ready.or(available).is_none() {
        return (Unavailable, "No ready or available replicas");
    }
    if s.condition("Available", "False")
        || ready.is_some_and(|n| n < desired)
        || available.is_some_and(|n| n < desired)
    {
        return (Degraded, "Replica availability below target");
    }
    if ready.is_none() {
        return (Unknown, "Readiness unavailable");
    }
    (Healthy, "Target replicas ready")
}

fn pod(s: &Status) -> Assessment {
    match s.phase.as_deref() {
        Some("Succeeded") => return (Healthy, "Pod completed"),
        Some("Failed") => return (Unavailable, "Pod failed"),
        Some("Unknown") => return (Unknown, "Pod status unknown"),
        _ => {}
    }
    if s.condition("PodScheduled", "False") {
        return (Unavailable, "Pod cannot be scheduled");
    }
    for container in s
        .init_container_statuses
        .iter()
        .chain(&s.container_statuses)
    {
        let Some(state) = &container.state else {
            continue;
        };
        match state.waiting.as_ref().and_then(|w| w.reason.as_deref()) {
            Some("CrashLoopBackOff") => return (Degraded, "Container repeatedly crashing"),
            Some("ImagePullBackOff" | "ErrImagePull" | "InvalidImageName") => {
                return (Unavailable, "Container image unavailable");
            }
            Some("CreateContainerConfigError" | "CreateContainerError" | "RunContainerError") => {
                return (Unavailable, "Container could not start");
            }
            _ => {}
        }
        if state.terminated.as_ref().is_some_and(|t| t.exit_code != 0) {
            return (Degraded, "Container exited unsuccessfully");
        }
    }
    match s.phase.as_deref() {
        Some("Pending") => (Progressing, "Pod starting"),
        Some("Running") if s.condition("Ready", "True") => (Healthy, "Pod ready"),
        Some("Running") if s.condition("Ready", "False") => (Degraded, "Pod running but not ready"),
        _ => (Unknown, "Pod readiness unavailable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn check(kind: &str, spec: Value, status: Value, expected: Health) {
        let item = serde_json::from_value(json!({
            "metadata":{"name":"unit","uid":"id","namespace":"ns","generation":2},
            "spec":spec,"status":status
        }))
        .unwrap();
        let (actual, reason) = derive(kind, &item);
        assert_eq!(actual, expected, "{kind}: {reason}");
        assert!(!reason.is_empty());
    }

    #[test]
    fn replica_counts_distinguish_missing_zero_partial_and_ready() {
        for kind in ["Deployment", "StatefulSet", "ReplicaSet"] {
            for (status, expected) in [
                (json!({}), Unknown),
                (json!({"readyReplicas":0}), Unavailable),
                (json!({"readyReplicas":1}), Degraded),
                (json!({"readyReplicas":2}), Healthy),
                (json!({"readyReplicas":2,"availableReplicas":1}), Degraded),
                (
                    json!({"readyReplicas":2,"observedGeneration":1}),
                    Progressing,
                ),
            ] {
                check(kind, json!({"replicas":2}), status, expected);
            }
            check(kind, json!({"replicas":0}), json!({}), Suspended);
        }
    }
    #[test]
    fn rollouts_do_not_hide_failure_or_treat_completion_as_progress() {
        for (reason, status, expected) in [
            ("NewReplicaSetAvailable", "True", Healthy),
            ("ReplicaSetUpdated", "True", Progressing),
            ("ProgressDeadlineExceeded", "False", Degraded),
        ] {
            check(
                "Deployment",
                json!({"replicas":1}),
                json!({"readyReplicas":1,"conditions":[{"type":"Progressing","reason":reason,"status":status}]}),
                expected,
            );
        }
        check(
            "Deployment",
            json!({"replicas":1}),
            json!({"readyReplicas":0,"conditions":[{"type":"ReplicaFailure","status":"True"}]}),
            Unavailable,
        );
        check("Deployment", json!({"paused":true}), json!({}), Suspended);
        check(
            "StatefulSet",
            json!({"replicas":1}),
            json!({"readyReplicas":1,"currentRevision":"old","updateRevision":"new"}),
            Progressing,
        );
    }
    #[test]
    fn daemonset_uses_scheduling_counts() {
        for (ready, updated, expected) in [
            (2, 2, Healthy),
            (1, 2, Degraded),
            (1, 1, Progressing),
            (0, 2, Unavailable),
        ] {
            check(
                "DaemonSet",
                json!({}),
                json!({"desiredNumberScheduled":2,"numberReady":ready,"updatedNumberScheduled":updated}),
                expected,
            );
        }
        check(
            "DaemonSet",
            json!({}),
            json!({"desiredNumberScheduled":0}),
            Unknown,
        );
    }
    #[test]
    fn terminal_job_conditions_override_retry_counts() {
        check(
            "Job",
            json!({}),
            json!({"failed":1,"conditions":[{"type":"Complete","status":"True"}]}),
            Healthy,
        );
        check(
            "Job",
            json!({}),
            json!({"conditions":[{"type":"Failed","status":"True"}]}),
            Unavailable,
        );
        check(
            "Job",
            json!({}),
            json!({"startTime":"2026-12-25T00:00:00Z","failed":1}),
            Progressing,
        );
        for kind in ["Job", "CronJob"] {
            check(kind, json!({"suspend":true}), json!({}), Suspended);
        }
        check("CronJob", json!({}), json!({}), Unknown);
        check(
            "CronJob",
            json!({}),
            json!({"lastScheduleTime":"2026-12-25T00:00:00Z","lastSuccessfulTime":"2026-12-25T00:01:00Z"}),
            Healthy,
        );
        check(
            "CronJob",
            json!({}),
            json!({"lastScheduleTime":"2026-12-25T00:00:00Z","lastSuccessfulTime":"2026-12-24T00:01:00Z"}),
            Unknown,
        );
    }
    #[test]
    fn pod_phase_readiness_and_startup_failures() {
        for (phase, ready, expected) in [
            ("Succeeded", "False", Healthy),
            ("Failed", "False", Unavailable),
            ("Pending", "False", Progressing),
            ("Running", "True", Healthy),
            ("Running", "False", Degraded),
            ("Running", "Unknown", Unknown),
        ] {
            check(
                "Pod",
                json!({}),
                json!({"phase":phase,"conditions":[{"type":"Ready","status":ready}]}),
                expected,
            );
        }
        for (reason, expected) in [
            ("ContainerCreating", Progressing),
            ("CrashLoopBackOff", Degraded),
            ("ImagePullBackOff", Unavailable),
        ] {
            check(
                "Pod",
                json!({}),
                json!({"phase":"Pending","initContainerStatuses":[{"name":"init","state":{"waiting":{"reason":reason}}}]}),
                expected,
            );
        }
        check(
            "Pod",
            json!({}),
            json!({"phase":"Pending","conditions":[{"type":"PodScheduled","status":"False"}]}),
            Unavailable,
        );
    }
}
