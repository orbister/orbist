use super::Load;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_cpu_percent: u8,
}

impl Default for Limits {
    fn default() -> Self {
        orbist_trace::skip!("Default constant");
        Self {
            max_cpu_percent: 90,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Busy {
    #[error("the machine is busy: {0}% CPU")]
    Cpu(u8),
}

pub fn admit(load: Load, limits: Limits) -> Result<(), Busy> {
    orbist_trace::skip!("Pure decision; the start request records the held outcome");
    if load.cpu_percent > limits.max_cpu_percent {
        Err(Busy::Cpu(load.cpu_percent))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_holds_a_busy_machine() {
        let limits = Limits::default();
        let load = |cpu_percent| Load {
            cpu_percent,
            ram_mib: 0,
        };
        assert_eq!(admit(load(50), limits), Ok(()));
        assert_eq!(admit(load(90), limits), Ok(()));
        assert_eq!(admit(load(95), limits), Err(Busy::Cpu(95)));
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]
    use super::*;

    #[kani::proof]
    fn limits_default__ninety_percent_cpu() {
        assert_eq!(Limits::default().max_cpu_percent, 90);
    }

    #[kani::proof]
    fn admit__only_above_the_configured_cpu_limit_is_busy() {
        let load = Load {
            cpu_percent: kani::any(),
            ram_mib: kani::any(),
        };
        let limits = Limits {
            max_cpu_percent: kani::any(),
        };
        let result = super::admit(load, limits);
        assert_eq!(result.is_ok(), load.cpu_percent <= limits.max_cpu_percent);
        if let Err(Busy::Cpu(measured)) = result {
            assert_eq!(measured, load.cpu_percent);
        }
        kani::cover!(load.cpu_percent == 90 && limits.max_cpu_percent == 90 && result.is_ok());
        kani::cover!(load.cpu_percent == 91 && limits.max_cpu_percent == 90 && result.is_err());
    }
}
