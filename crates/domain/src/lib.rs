pub mod decisions;
pub mod plan;
pub mod projects;
pub mod recovery;
pub mod stop;
pub mod tasks;

#[derive(Debug, PartialEq, Eq)]
pub struct TaskKeySplit<'a> {
    pub project: &'a str,
    pub number: &'a str,
}

#[must_use]
pub fn split_task_key(key: &str) -> Option<TaskKeySplit<'_>> {
    let (project, digits) = key.split_once('-')?;
    if !(2..=4).contains(&project.len())
        || !project
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        || !(1..=9).contains(&digits.len())
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let number_with_hyphen = &key[project.len()..];
    Some(TaskKeySplit {
        project,
        number: number_with_hyphen,
    })
}

#[cfg(kani)]
mod proofs {
    #![allow(non_snake_case)]

    use super::*;

    fn expected(project: &'static str, digits: usize) -> Option<TaskKeySplit<'static>> {
        (1..=9).contains(&digits).then_some(TaskKeySplit {
            project,
            number: &"-0000000078"[..digits + 1],
        })
    }

    #[kani::proof]
    #[kani::unwind(11)]
    fn split_task_key__two() {
        let m = usize::from(kani::any::<u8>() % 11);
        let parts = split_task_key(&"Z0-0000000078"[..3 + m]);
        assert_eq!(parts, expected("Z0", m));
    }

    #[kani::proof]
    #[kani::unwind(11)]
    fn split_task_key__three() {
        let m = usize::from(kani::any::<u8>() % 11);
        let parts = split_task_key(&"9Z0-0000000078"[..4 + m]);
        assert_eq!(parts, expected("9Z0", m));
    }

    #[kani::proof]
    #[kani::unwind(11)]
    fn split_task_key__four() {
        let m = usize::from(kani::any::<u8>() % 11);
        let parts = split_task_key(&"A9Z0-0000000078"[..5 + m]);
        assert_eq!(parts, expected("A9Z0", m));
    }

    #[kani::proof]
    #[kani::unwind(12)]
    fn split_task_key__invalid_project_width() {
        for m in 0..11 {
            assert!(split_task_key(&"-0000000078"[..1 + m]).is_none());
            assert!(split_task_key(&"0-0000000078"[..2 + m]).is_none());
            assert!(split_task_key(&"XA9Z0-0000000078"[..6 + m]).is_none());
        }
    }

    #[kani::proof]
    #[kani::unwind(7)]
    fn split_task_key__ascii() {
        let ascii = || kani::any::<u8>() & 127;
        let bytes = [ascii(), ascii(), b'-', ascii()];
        let key = std::str::from_utf8(&bytes).unwrap();
        let split = split_task_key(key);
        let project = |b| matches!(b, b'A'..=b'Z' | b'0'..=b'9');
        assert_eq!(
            split.is_some(),
            project(bytes[0]) && project(bytes[1]) && matches!(bytes[3], b'0'..=b'9')
        );
        if let Some(parts) = split {
            assert_eq!(parts.project, &key[..2]);
            assert_eq!(parts.number, &key[2..]);
        }
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn split_task_key__malformed() {
        assert!(split_task_key("").is_none());
        assert!(split_task_key("ÉB-1").is_none());
        assert!(split_task_key("AB-١").is_none());
        assert!(split_task_key("AB-1-plan").is_none());
        assert!(split_task_key("AB--1").is_none());
        assert!(split_task_key("AB1").is_none());
        assert!(split_task_key(" AB-1").is_none());
        assert!(split_task_key("AB-1\n").is_none());
    }
}
