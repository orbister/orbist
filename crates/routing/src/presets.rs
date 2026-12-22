use crate::{Admission, ResourceBudget};

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Preset {
    #[default]
    Dedicated,
    Balanced,
    Background,
    Paused,
}

impl Preset {
    fn share(self, limit: u64) -> u64 {
        orbist_trace::skip!("Per-resource budget calculation from the selected machine preset");
        match self {
            Self::Dedicated => limit,
            Self::Balanced => limit - limit.div_ceil(4),
            Self::Background => limit / 2,
            Self::Paused => 0,
        }
    }
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy)]
pub struct Dimension {
    pub used: u64,
    pub total: u64,
    pub cap: Option<u64>,
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy)]
pub struct Reading {
    pub preset: Preset,
    pub cpu: Dimension,
    pub ram: Dimension,
    pub disk: Dimension,
    pub network: Dimension,
    pub gpu: Dimension,
    pub battery_percent: Option<u8>,
    pub celsius: u8,
    pub hour: u8,
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub min_battery_percent: u8,
    pub max_celsius: u8,
    pub hours: Option<(u8, u8)>,
}

impl Limits {
    fn open_at(self, hour: u8) -> bool {
        match self.hours {
            None => true,
            Some((from, until)) if from <= until => from <= hour && hour < until,
            Some((from, until)) => from <= hour || hour < until,
        }
    }
}

fn budget(preset: Preset, dimension: Dimension) -> ResourceBudget {
    orbist_trace::skip!("Pure headroom calculation repeated for each resource dimension");
    let limit = dimension
        .cap
        .map_or(dimension.total, |cap| cap.min(dimension.total));
    let ceiling = preset.share(limit);
    ResourceBudget {
        used: dimension.used,
        limit,
        headroom: ceiling.saturating_sub(dimension.used),
    }
}

#[must_use]
pub fn admission(reading: &Reading, limits: &Limits) -> Admission {
    let preset = reading.preset;
    Admission {
        paused: preset == Preset::Paused,
        battery_blocked: reading
            .battery_percent
            .is_some_and(|percent| percent < limits.min_battery_percent),
        thermal_blocked: reading.celsius > limits.max_celsius,
        outside_schedule: !limits.open_at(reading.hour),
        cpu: budget(preset, reading.cpu),
        ram: budget(preset, reading.ram),
        disk: budget(preset, reading.disk),
        network: budget(preset, reading.network),
        gpu: budget(preset, reading.gpu),
    }
}

#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Pressure {
    pub free_mib: u64,
    pub agent_limit: u32,
    pub build_limit: u32,
    pub agents: u32,
    pub builds: u32,
    pub battery_percent: Option<u8>,
    pub min_battery: u8,
    pub celsius: u8,
    pub max_celsius: u8,
}

impl Pressure {
    pub fn constrain(self, worker: &mut crate::Worker<'_>) {
        let a = &mut worker.admission;
        a.ram.headroom = a.ram.headroom.min(self.free_mib);
        a.battery_blocked |= self
            .battery_percent
            .is_some_and(|pct| pct < self.min_battery || pct > 100);
        a.thermal_blocked |= self.celsius > self.max_celsius;
        worker.agent_slots.capacity = worker.agent_slots.capacity.min(self.agent_limit);
        worker.build_slots.capacity = worker.build_slots.capacity.min(self.build_limit);
        worker.agent_slots.active = worker.agent_slots.active.max(self.agents);
        worker.build_slots.active = worker.build_slots.active.max(self.builds);
    }
}

#[cfg(test)]
mod tests {
    use super::{Dimension, Preset, budget};

    #[test]
    fn a_dedicated_machine_keeps_all_of_an_enormous_limit() {
        let dimension = Dimension {
            used: 0,
            total: u64::MAX,
            cap: None,
        };
        assert_eq!(budget(Preset::Dedicated, dimension).headroom, u64::MAX);
        assert_eq!(
            budget(Preset::Balanced, dimension).headroom,
            13_835_058_055_282_163_711
        );
        assert_eq!(budget(Preset::Paused, dimension).headroom, 0);
    }

    #[test]
    fn shares_of_ordinary_limits_are_unchanged() {
        let dimension = Dimension {
            used: 10,
            total: 1000,
            cap: Some(800),
        };
        assert_eq!(budget(Preset::Balanced, dimension).headroom, 590);
        assert_eq!(budget(Preset::Background, dimension).headroom, 390);
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    #[kani::proof]
    fn preset_share__exact_floor_of_machine_fraction() {
        let limit: u64 = kani::any();
        let balanced = u128::from(Preset::Balanced.share(limit));
        let background = u128::from(Preset::Background.share(limit));
        assert_eq!(Preset::Dedicated.share(limit), limit);
        assert_eq!(Preset::Paused.share(limit), 0);
        let n = u128::from(limit);
        assert!(4 * balanced <= 3 * n && 3 * n < 4 * (balanced + 1));
        assert!(2 * background <= n && n < 2 * (background + 1));
        assert!(background <= balanced && balanced <= n);
        assert!(Preset::Balanced.share(100) > Preset::Background.share(100));
        assert!(Preset::Background.share(100) > Preset::Paused.share(100));
    }

    #[kani::proof]
    fn limits_open_at__always_open_without_hours() {
        let limits = Limits {
            min_battery_percent: kani::any(),
            max_celsius: kani::any(),
            hours: None,
        };
        assert!(limits.open_at(kani::any()));
    }

    #[kani::proof]
    fn limits_open_at__same_day_window_is_half_open() {
        let from: u8 = kani::any();
        let until: u8 = kani::any();
        let hour: u8 = kani::any();
        kani::assume(from < until);
        kani::cover!(hour >= from && hour < until);
        let limits = Limits {
            min_battery_percent: 0,
            max_celsius: 0,
            hours: Some((from, until)),
        };
        assert_eq!(limits.open_at(hour), hour >= from && hour < until);
        assert!(limits.open_at(from));
        assert!(!limits.open_at(until));
    }

    #[kani::proof]
    fn limits_open_at__overnight_window_wraps_midnight() {
        let from: u8 = kani::any();
        let until: u8 = kani::any();
        let hour: u8 = kani::any();
        kani::assume(from > until);
        kani::cover!(hour >= from);
        kani::cover!(hour < until);
        let limits = Limits {
            min_battery_percent: 0,
            max_celsius: 0,
            hours: Some((from, until)),
        };
        assert_eq!(limits.open_at(hour), !(hour >= until && hour < from));
        assert!(limits.open_at(from));
        assert!(!limits.open_at(until));
    }

    #[kani::proof]
    fn limits_open_at__empty_window_is_never_open() {
        let edge: u8 = kani::any();
        let limits = Limits {
            min_battery_percent: 0,
            max_celsius: 0,
            hours: Some((edge, edge)),
        };
        assert!(!limits.open_at(kani::any()));
    }

    #[kani::proof]
    fn budget__never_exceeds_the_machine_or_the_cap_and_never_overflows() {
        let preset: Preset = kani::any();
        let dimension: Dimension = kani::any();
        let result = super::budget(preset, dimension);
        assert!(result.limit <= dimension.total);
        if let Some(cap) = dimension.cap {
            assert!(result.limit <= cap);
        }
        assert_eq!(
            result.limit,
            dimension.total.min(dimension.cap.unwrap_or(u64::MAX))
        );
        assert_eq!(result.used, dimension.used);
        assert_eq!(
            result.headroom,
            preset.share(result.limit).saturating_sub(dimension.used)
        );
        assert!(result.headroom <= result.limit);
        assert!(result.headroom <= result.limit.saturating_sub(dimension.used));
    }

    #[kani::proof]
    fn budget__paused_has_no_headroom_and_dedicated_has_all_of_it() {
        let dimension: Dimension = kani::any();
        assert_eq!(super::budget(Preset::Paused, dimension).headroom, 0);
        let all = super::budget(Preset::Dedicated, dimension);
        assert_eq!(all.headroom, all.limit.saturating_sub(dimension.used));
    }

    #[kani::proof]
    fn admission__flags_follow_the_reading() {
        let reading: Reading = kani::any();
        let limits: Limits = kani::any();
        let result = super::admission(&reading, &limits);
        assert_eq!(result.paused, reading.preset == Preset::Paused);
        assert_eq!(result.thermal_blocked, reading.celsius > limits.max_celsius);
        assert_eq!(result.outside_schedule, !limits.open_at(reading.hour));
        match reading.battery_percent {
            None => {
                assert!(!result.battery_blocked);
            }
            Some(p) => assert_eq!(result.battery_blocked, p < limits.min_battery_percent),
        }
    }

    #[kani::proof]
    fn admission__resource_budgets_are_the_per_dimension_budgets() {
        let reading: Reading = kani::any();
        let limits: Limits = kani::any();
        let result = super::admission(&reading, &limits);
        let check = |actual: ResourceBudget, dimension: Dimension| {
            let expected = super::budget(reading.preset, dimension);
            assert_eq!(actual.used, expected.used);
            assert_eq!(actual.limit, expected.limit);
            assert_eq!(actual.headroom, expected.headroom);
        };
        check(result.cpu, reading.cpu);
        check(result.ram, reading.ram);
        check(result.disk, reading.disk);
        check(result.network, reading.network);
        check(result.gpu, reading.gpu);
        assert!(result.network.headroom <= result.network.limit);
        assert!(result.gpu.limit <= reading.gpu.total);
    }

    #[kani::proof]
    fn pressure_constrain__only_ever_tightens() {
        let pressure: Pressure = kani::any();
        let before = crate::Worker {
            permissions: &[],
            config: None,
            trusted: kani::any(),
            connection: crate::Connection::Local,
            agent_slots: kani::any(),
            build_slots: kani::any(),
            admission: kani::any(),
            quality: kani::any(),
        };
        let mut worker = before;
        pressure.constrain(&mut worker);
        assert!(worker.admission.ram.headroom <= before.admission.ram.headroom);
        assert!(worker.admission.ram.headroom <= pressure.free_mib);
        assert!(worker.agent_slots.capacity <= before.agent_slots.capacity);
        assert!(worker.agent_slots.capacity <= pressure.agent_limit);
        assert!(worker.build_slots.capacity <= before.build_slots.capacity);
        assert!(worker.build_slots.capacity <= pressure.build_limit);
        assert!(worker.agent_slots.active >= before.agent_slots.active);
        assert!(worker.agent_slots.active >= pressure.agents);
        assert!(worker.build_slots.active >= before.build_slots.active);
        assert!(worker.build_slots.active >= pressure.builds);
        assert!(!before.admission.battery_blocked || worker.admission.battery_blocked);
        assert!(!before.admission.thermal_blocked || worker.admission.thermal_blocked);
        assert_eq!(worker.admission.paused, before.admission.paused);
        assert_eq!(worker.quality, before.quality);
        assert_eq!(worker.trusted, before.trusted);
    }

    #[kani::proof]
    fn pressure_constrain__blocks_on_low_battery_overflow_percent_and_heat() {
        let pressure: Pressure = kani::any();
        let mut worker = crate::Worker {
            permissions: &[],
            config: None,
            trusted: true,
            connection: crate::Connection::Local,
            agent_slots: kani::any(),
            build_slots: kani::any(),
            admission: crate::Admission::UNRESTRICTED,
            quality: 0,
        };
        pressure.constrain(&mut worker);
        if let Some(pct) = pressure.battery_percent {
            if pct < pressure.min_battery || pct > 100 {
                assert!(worker.admission.battery_blocked);
                kani::cover!(pct > 100);
            }
        } else {
            assert!(!worker.admission.battery_blocked);
        }
        assert_eq!(
            worker.admission.thermal_blocked,
            pressure.celsius > pressure.max_celsius
        );
    }
}
