use std::{env, net::SocketAddr};

pub fn bind_address() -> Result<SocketAddr, &'static str> {
    fn setting(name: &str, fallback: &str) -> Result<String, &'static str> {
        match env::var(name) {
            Ok(value) => Ok(value),
            Err(env::VarError::NotPresent) => Ok(fallback.into()),
            Err(_) => Err("configuration must be valid Unicode"),
        }
    }
    validate(
        &setting("HALO_MODE", "mock")?,
        &setting("HALO_BIND", "127.0.0.1:8080")?,
    )
}

fn validate(mode: &str, bind: &str) -> Result<SocketAddr, &'static str> {
    if mode != "mock" {
        return Err("HALO_MODE must be mock until Kubernetes access is implemented");
    }
    let addr: SocketAddr = bind.parse().map_err(|_| "HALO_BIND must be an IP:port")?;
    if !addr.ip().is_loopback() || addr.port() == 0 {
        return Err("HALO_BIND requires a loopback address and nonzero port");
    }
    Ok(addr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_local_addresses() {
        for addr in ["127.0.0.1:8080", "[::1]:9000"] {
            assert_eq!(validate("mock", addr), Ok(addr.parse().unwrap()));
        }
    }

    #[test]
    fn rejects_unsafe_or_invalid_settings() {
        for mode in ["", "kubeconfig", "in-cluster", "typo"] {
            assert!(validate(mode, "127.0.0.1:8080").is_err());
        }
        for addr in ["localhost", "0.0.0.0:8080", "[::]:9000", "127.0.0.1:0"] {
            assert!(validate("mock", addr).is_err());
        }
    }
}
