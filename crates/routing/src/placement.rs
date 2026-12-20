#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Device,
    Cloud,
}

#[must_use]
pub fn recommend(task: &str) -> Placement {
    orbist_trace::skip!("Placement advice runs while editing a private draft");
    let task = task.to_lowercase();
    if task.trim().is_empty()
        || [
            "cache",
            "gpu",
            "heavy",
            "dependency",
            "dependencies",
            "sign in",
            "login",
            "local",
            "tool",
            "ask me",
            "approval",
            "interactive",
            "decide",
            "secret",
        ]
        .iter()
        .any(|need| task.contains(need))
    {
        Placement::Device
    } else {
        Placement::Cloud
    }
}

#[test]
fn independent_work_can_leave_the_device() {
    assert!(recommend("Update README") == Placement::Cloud);
    assert!(recommend("Build with local GPU cache") == Placement::Device);
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    #[kani::proof]
    #[kani::unwind(4)]
    fn recommend__blank_task_stays_on_device() {
        assert!(super::recommend(" ") == Placement::Device);
        assert!(super::recommend("\t") == Placement::Device);
        assert!(super::recommend("") == Placement::Device);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn recommend__needing_the_device_stays_on_device_in_any_case() {
        assert!(super::recommend("gpu") == Placement::Device);
        assert!(super::recommend("gpU") == Placement::Device);
        assert!(super::recommend("gPu") == Placement::Device);
        assert!(super::recommend("gPU") == Placement::Device);
        assert!(super::recommend("Gpu") == Placement::Device);
        assert!(super::recommend("GpU") == Placement::Device);
        assert!(super::recommend("GPu") == Placement::Device);
        assert!(super::recommend("GPU") == Placement::Device);
    }

    #[kani::proof]
    #[kani::unwind(15)]
    fn recommend__independent_work_can_go_to_the_cloud() {
        let advice = if kani::any() {
            super::recommend("fix typo")
        } else {
            super::recommend("read")
        };
        assert!(advice == Placement::Cloud);
    }
}
