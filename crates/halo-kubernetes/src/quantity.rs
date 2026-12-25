use halo_core::metrics::{Amount, Budget};
use serde::Deserialize;

#[derive(Default, Deserialize)]
pub(super) struct Quantities {
    cpu: Option<String>,
    memory: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Requirements {
    requests: Quantities,
    limits: Quantities,
}

impl Requirements {
    pub fn budget(&self) -> Budget {
        Budget {
            requests: self.requests.amount(),
            limits: self.limits.amount(),
        }
    }
}
impl Quantities {
    pub fn amount(&self) -> Amount {
        amount(self.cpu.as_deref(), self.memory.as_deref())
    }
}

pub fn amount(cpu: Option<&str>, memory: Option<&str>) -> Amount {
    Amount {
        cpu_millis: cpu.and_then(parse).map(|v| v * 1000.),
        memory_bytes: memory.and_then(parse).map(f64::ceil),
    }
}

fn parse(raw: &str) -> Option<f64> {
    let i = raw
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '+')
        .unwrap_or(raw.len());
    let (num, suffix) = raw.split_at(i);
    let n = num.parse::<f64>().ok()?;
    let factor = match suffix {
        "" => 1.,
        "n" => 1e-9,
        "u" => 1e-6,
        "m" => 1e-3,
        "k" => 1e3,
        "M" => 1e6,
        "G" => 1e9,
        "T" => 1e12,
        "P" => 1e15,
        "E" => 1e18,
        "Ki" => 1024.,
        "Mi" => 1024f64.powi(2),
        "Gi" => 1024f64.powi(3),
        "Ti" => 1024f64.powi(4),
        "Pi" => 1024f64.powi(5),
        "Ei" => 1024f64.powi(6),
        s if s.starts_with(['e', 'E']) => 10f64.powi(s[1..].parse().ok()?),
        _ => return None,
    };
    let v = n * factor;
    (v.is_finite() && v <= i64::MAX as f64).then_some(v)
}

pub fn combine(a: Amount, b: Amount, op: fn(f64, f64) -> f64) -> Amount {
    let merge = |x: Option<f64>, y: Option<f64>| match (x, y) {
        (Some(x), Some(y)) => Some(op(x, y)),
        _ => x.or(y),
    };
    Amount {
        cpu_millis: merge(a.cpu_millis, b.cpu_millis),
        memory_bytes: merge(a.memory_bytes, b.memory_bytes),
    }
}
pub fn sum(a: Amount, b: Amount) -> Amount {
    combine(a, b, |x, y| x + y)
}
pub fn add(a: Budget, b: Budget) -> Budget {
    Budget {
        requests: sum(a.requests, b.requests),
        limits: sum(a.limits, b.limits),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn units_and_missing() {
        assert_eq!(
            amount(Some("2500000n"), Some("1.5Gi")),
            Amount {
                cpu_millis: Some(2.5),
                memory_bytes: Some(1610612736.)
            }
        );
        assert_eq!(parse("1e3"), Some(1000.));
        assert_eq!(parse("500m"), Some(0.5));
        assert_eq!(parse("23M"), Some(23000000.));
        assert_eq!(parse("2Ki"), Some(2048.));
        assert_eq!(parse("0"), Some(0.));
        for bad in ["", "-1", "NaN", "2GB", "1e400"] {
            assert_eq!(parse(bad), None);
        }
    }
}
