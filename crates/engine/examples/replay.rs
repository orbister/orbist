use orbist_engine::diagnostics::{Corpus, DiagnosticEvent, Event};
use serde::Deserialize;
use std::{env, error::Error, fs, path::PathBuf};

#[derive(Deserialize)]
struct Export {
    version: u64,
    events: Vec<DiagnosticEvent>,
}

fn decode(bytes: &[u8]) -> Result<Corpus, Box<dyn Error>> {
    let export: Export = serde_json::from_slice(bytes)?;
    if export.version != 1 || export.events.iter().any(|event| event.version != 1) {
        return Err("unsupported diagnostic version".into());
    }
    Ok(Corpus {
        events: export.events,
        issues: Vec::new(),
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = PathBuf::from(env::args_os().nth(1).ok_or("usage: replay CORPUS.json")?);
    let corpus = decode(&fs::read(&path)?)?;
    if !orbist_store::Corpus::matches(&path, &serde_json::to_value(&corpus.events)?, 1)? {
        return Err("diagnostic provenance mismatch".into());
    }
    for line in corpus.replay(0, 0, |elapsed, _, event| {
        format!("+{elapsed}ms {:?} task={}", event.kind, event.id)
    }) {
        orbist_trace::out!("{line}");
    }
    let dispatch = corpus.compare(Event::Dispatch, &[]);
    let supervision = corpus.compare(Event::Supervision, &dispatch.found);
    orbist_trace::out!(
        "dispatched={} missing_supervision={:?} duplicate_dispatch={:?}",
        dispatch.found.len(),
        supervision.missing,
        dispatch.duplicates
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_v1_export() -> Result<(), Box<dyn Error>> {
        let events = serde_json::json!([
            {"version":1,"kind":"dispatch","id":9,"at":200},
            {"version":1,"kind":"error","id":9,"at":215}
        ]);
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("corpus.json");
        orbist_store::Corpus::stage(&path, &events, 1)?.publish()?;
        let corpus = decode(&fs::read(&path)?)?;
        assert_eq!(corpus.replay(0, 0, |t, _, e| (t, e.id)), [(0, 9), (15, 9)]);
        assert!(decode(br#"{"version":2,"events":[]}"#).is_err());
        assert!(
            decode(br#"{"version":1,"events":[{"version":2,"kind":"dispatch","id":1,"at":1}]}"#)
                .is_err()
        );
        assert!(decode(b"{").is_err());
        Ok(())
    }
}
