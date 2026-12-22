use orbist_engine::execution::{TOOL_ADAPTERS, ToolCall, ToolError, revoke_tools, use_tool};

use super::{Action, Unsupported, execution::caller};
use crate::{Sim, world::FAILED};

fn granted_tool(task: &str, tool: &str, owner: Option<&str>, fault: bool) -> bool {
    TOOL_ADAPTERS.contains(&tool) && owner == Some(task) && !(tool == "secret" && fault)
}

impl Sim {
    pub(super) fn tool(&mut self, device: &str, action: Action<'_>) -> Result<bool, Unsupported> {
        match action {
            Action::Invoke(task, tool)
                if granted_tool(
                    task,
                    tool,
                    self.world.bound.get(tool).map(String::as_str),
                    self.world.faults.contains_key(device),
                ) =>
            {
                let peer = self.claimed(device)?;
                let writer = self.world.writer(device)?;
                let mut journal = self.world.journal(&writer)?;
                let call = ToolCall {
                    task,
                    tool,
                    peer: &peer,
                    now: self.now,
                };
                let mut service = caller(&mut self.world, device, &writer);
                match use_tool(&mut journal, &self.coordinator, &mut service, &call) {
                    Ok(_) => Ok(true),
                    Err(refused @ (ToolError::Revoked | ToolError::Ungranted)) => {
                        self.world.refuse(device, &refused.to_string())?;
                        Ok(true)
                    }
                    Err(_) => Err(FAILED),
                }
            }
            Action::Revoke(task) if self.world.bound.values().any(|owner| owner == task) => {
                let mut journal = self.world.journal(&self.world.home)?;
                revoke_tools(&mut journal, &mut self.coordinator, task).map_err(|_| FAILED)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    #[kani::unwind(22)]
    fn granted_tool__task_and_secret_scope() {
        let adapter: usize = kani::any();
        kani::assume(adapter <= TOOL_ADAPTERS.len());
        let tool = TOOL_ADAPTERS.get(adapter).copied().unwrap_or("unknown");
        let owner = match kani::any::<u8>() {
            0 => None,
            1 => Some("t"),
            _ => Some("u"),
        };
        let fault = kani::any();
        let granted = granted_tool("t", tool, owner, fault);
        if owner != Some("t") || adapter == TOOL_ADAPTERS.len() {
            assert!(!granted);
        } else if tool == "secret" {
            assert_ne!(granted, fault);
        } else {
            assert!(granted);
        }
        kani::cover!(granted && tool == "secret");
        kani::cover!(owner == Some("t") && tool == "secret" && fault && !granted);
    }
}
