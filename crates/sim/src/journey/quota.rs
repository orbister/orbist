use orbist_engine::execution::{
    Allowance, QuotaError, Sample, allowance, charges, queue, report_quota, spend,
};

use super::Unsupported;
use crate::{Sim, world::FAILED};

fn window(label: &str) -> Result<u64, Unsupported> {
    ["old", "reset", "now"]
        .iter()
        .zip(1..)
        .find_map(|(known, order)| (*known == label).then_some(order))
        .ok_or(Unsupported("quota window"))
}

fn units(text: &str) -> Result<u64, Unsupported> {
    text.parse().map_err(|_| Unsupported("quota units"))
}

fn launch_allowed(
    samples: impl Iterator<Item = Result<Allowance, Unsupported>>,
) -> Result<bool, Unsupported> {
    let mut empty = true;
    for sample in samples {
        empty = false;
        if let Allowance::Fresh(1..) = sample? {
            return Ok(true);
        }
    }
    Ok(empty)
}

impl Sim {
    pub(super) fn hold_task(&mut self, task: &str) -> Result<(), Unsupported> {
        let mut journal = self.world.journal(&self.world.home)?;
        queue(&mut journal, task).map_err(|_| FAILED)
    }

    pub(super) fn may_launch(&self) -> Result<bool, Unsupported> {
        let journal = self.world.journal(&self.world.home)?;
        launch_allowed(
            self.world
                .accounts
                .iter()
                .map(|account| allowance(&journal, account).map_err(|_| FAILED)),
        )
    }

    pub(super) fn report_allowance(
        &mut self,
        device: &str,
        account: &str,
        label: &str,
        remaining: &str,
    ) -> Result<(), Unsupported> {
        if self.world.faults.get(device).map(String::as_str) == Some("incompatible reader") {
            let key = self.node_key(device)?;
            self.coordinator
                .withdraw_capability(&key, orbist_protocol::QUOTA_READER)
                .map_err(|_| FAILED)?;
        }
        let sample = Sample {
            window: window(label)?,
            remaining: units(remaining)?,
        };
        self.world.accounts.insert(account.to_owned());
        let reader = self.sender(device)?;
        let mut journal = self.world.journal(&self.world.home)?;
        match report_quota(&mut journal, &self.coordinator, &reader, account, sample) {
            Ok(()) | Err(QuotaError::Refused(_)) => Ok(()),
            Err(QuotaError::Journal(_)) => Err(FAILED),
        }
    }

    pub(super) fn charge(
        &mut self,
        account: &str,
        charge: &str,
        amount: &str,
    ) -> Result<(), Unsupported> {
        self.world
            .charged
            .insert(charge.to_owned(), (account.to_owned(), amount.to_owned()));
        let mut journal = self.world.journal(&self.world.home)?;
        spend(&mut journal, account, charge, units(amount)?).map_err(|_| FAILED)
    }

    pub(super) fn recharge(&mut self, charge: &str) -> Result<bool, Unsupported> {
        let Some((account, amount)) = self.world.charged.get(charge).cloned() else {
            return Ok(false);
        };
        self.charge(&account, charge, &amount)?;
        Ok(true)
    }

    pub(super) fn remaining(&self, account: &str) -> Result<Vec<String>, Unsupported> {
        let journal = self.world.journal(&self.world.home)?;
        let text = match allowance(&journal, account).map_err(|_| FAILED)? {
            Allowance::Unknown => "unknown".to_owned(),
            Allowance::Stale(left) | Allowance::Fresh(left) => left.to_string(),
        };
        Ok(vec![text])
    }

    pub(super) fn charged(&self, account: &str) -> Result<Vec<String>, Unsupported> {
        let journal = self.world.journal(&self.world.home)?;
        charges(&journal, account).map_err(|_| FAILED)
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    #[kani::unwind(4)]
    fn launch_allowed__fresh_balance_or_no_accounts() {
        let accounts: usize = kani::any();
        kani::assume(accounts <= 3);
        let states: [u8; 3] = kani::any();
        let units: [u64; 3] = kani::any();
        let allowed = launch_allowed((0..accounts).map(|i| match states[i] {
            0 => Err(FAILED),
            1 => Ok(Allowance::Unknown),
            2 => Ok(Allowance::Stale(units[i])),
            _ => Ok(Allowance::Fresh(units[i])),
        }));
        let usable = (0..accounts).find(|&i| states[i] >= 3 && units[i] > 0);
        let error = (0..accounts).find(|&i| states[i] == 0);
        if error.is_some_and(|i| i < usable.unwrap_or(accounts)) {
            assert!(allowed.is_err());
        } else {
            assert_eq!(allowed.unwrap(), accounts == 0 || usable.is_some());
        }
        kani::cover!(accounts == 3 && usable == Some(2) && error.is_none());
        kani::cover!(accounts == 2 && usable.is_none() && error.is_none());
    }
}
