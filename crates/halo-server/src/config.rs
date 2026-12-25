use std::{env, net::SocketAddr, path::PathBuf};

pub enum Mode {
    Kubeconfig { path: PathBuf, context: String },
    InCluster,
}

pub fn load() -> Result<(SocketAddr, Mode), &'static str> {
    parse(|key| match env::var(key) {
        Ok(value) => Ok(Some(value)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(_) => Err("configuration must be valid Unicode"),
    })
}

fn parse(
    get: impl Fn(&str) -> Result<Option<String>, &'static str>,
) -> Result<(SocketAddr, Mode), &'static str> {
    let addr: SocketAddr = get("HALO_BIND")?
        .as_deref()
        .unwrap_or("127.0.0.1:8787")
        .parse()
        .map_err(|_| "HALO_BIND must be an IP:port")?;
    if !addr.ip().is_loopback() || addr.port() == 0 {
        return Err("HALO_BIND requires a loopback address and nonzero port");
    }
    let mode = match get("HALO_MODE")?.as_deref().ok_or("HALO_MODE required")? {
        "kubeconfig" => Mode::Kubeconfig {
            path: get("HALO_KUBECONFIG")?
                .filter(|s| !s.trim().is_empty())
                .ok_or("HALO_KUBECONFIG required")?
                .into(),
            context: get("HALO_KUBE_CONTEXT")?
                .filter(|s| !s.trim().is_empty())
                .ok_or("HALO_KUBE_CONTEXT required")?,
        },
        "in-cluster" => Mode::InCluster,
        _ => return Err("HALO_MODE must be kubeconfig or in-cluster"),
    };
    Ok((addr, mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_mode_fails_closed() {
        assert!(parse(|_| Ok(None)).is_err());
    }

    #[test]
    fn modes_require_explicit_sources() {
        let settings = |path: &str, context: &str| {
            parse(|key| {
                Ok(match key {
                    "HALO_MODE" => Some("kubeconfig".into()),
                    "HALO_KUBECONFIG" => Some(path.into()),
                    "HALO_KUBE_CONTEXT" => Some(context.into()),
                    _ => None,
                })
            })
        };
        assert!(settings("", "demo").is_err());
        assert!(settings("file", " ").is_err());
        assert!(matches!(
            settings("file", "demo"),
            Ok((_, Mode::Kubeconfig { .. }))
        ));
        assert!(matches!(
            parse(|key| Ok((key == "HALO_MODE").then(|| "in-cluster".into()))),
            Ok((_, Mode::InCluster))
        ));
    }

    #[test]
    fn rejects_unsafe_or_invalid_settings() {
        for mode in ["", "kubeconfig", "typo"] {
            assert!(parse(|key| Ok((key == "HALO_MODE").then(|| mode.into()))).is_err());
        }
        for addr in ["localhost", "0.0.0.0:8080", "[::]:9000", "127.0.0.1:0"] {
            assert!(parse(|key| Ok((key == "HALO_BIND").then(|| addr.into()))).is_err());
        }
    }
}
