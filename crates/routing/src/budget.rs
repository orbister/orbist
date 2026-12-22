#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub limit: u64,
    pub spent: u64,
    pub reset: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverBudget {
    pub estimate: u64,
    pub spent: u64,
    pub limit: u64,
    pub reset: Option<u64>,
}

impl Budget {
    pub fn admit(self, estimate: u64) -> Result<(), OverBudget> {
        let fits = self.spent < self.limit && estimate <= self.limit - self.spent;
        if fits {
            Ok(())
        } else {
            Err(OverBudget {
                estimate,
                spent: self.spent,
                limit: self.limit,
                reset: self.reset,
            })
        }
    }
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    #[kani::proof]
    fn budget_admit__ok_means_it_fits_without_overflow() {
        let budget = Budget {
            limit: kani::any(),
            spent: kani::any(),
            reset: kani::any(),
        };
        let estimate: u64 = kani::any();
        let fits = budget.spent < budget.limit
            && u128::from(budget.spent) + u128::from(estimate) <= u128::from(budget.limit);
        assert_eq!(budget.admit(estimate).is_ok(), fits);
        kani::cover!(fits);
        kani::cover!(!fits);
    }

    #[kani::proof]
    fn budget_admit__refusal_reports_the_inputs() {
        let budget = Budget {
            limit: kani::any(),
            spent: kani::any(),
            reset: kani::any(),
        };
        let estimate: u64 = kani::any();
        if let Err(over) = budget.admit(estimate) {
            assert_eq!(over.estimate, estimate);
            assert_eq!(over.spent, budget.spent);
            assert_eq!(over.limit, budget.limit);
            assert_eq!(over.reset, budget.reset);
        }
    }

    #[kani::proof]
    fn budget_admit__exhausted_budget_admits_nothing() {
        let limit: u64 = kani::any();
        let spent: u64 = kani::any();
        kani::assume(spent >= limit);
        kani::cover!(spent == limit);
        let budget = Budget {
            limit,
            spent,
            reset: None,
        };
        assert!(budget.admit(kani::any()).is_err());
    }
}
