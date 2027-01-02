//! Receipt stamp: `build` seals `result.json` against the files next to it and
//! `verify` recomputes it. The stamp is an unkeyed SHA-256, so it detects edits
//! and swapped files, not a forger who recomputes the hashes.

use crate::receipt::Receipt;
use crate::sha256::hex_digest;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const ALGORITHM: &str = "sha256";

#[derive(Debug, Clone, Serialize)]
pub struct Stamp {
    pub algorithm: &'static str,
    pub glb_sha256: Option<String>,
    pub script_sha256: Option<String>,
    pub preview_sha256: Option<String>,
    /// Hash of the whole receipt, including the three file hashes above.
    pub receipt_sha256: String,
}

pub fn seal(receipt: &mut Receipt, dir: &Path) {
    let file_hash = |name: &str| std::fs::read(dir.join(name)).ok().map(|b| hex_digest(&b));
    receipt.stamp = Some(Stamp {
        algorithm: ALGORITHM,
        glb_sha256: file_hash("model.glb"),
        script_sha256: file_hash("script.txt"),
        preview_sha256: file_hash("four_view.png"),
        receipt_sha256: String::new(),
    });
    let digest = serde_json::to_value(&*receipt).map(receipt_digest);
    if let (Ok(digest), Some(stamp)) = (digest, receipt.stamp.as_mut()) {
        stamp.receipt_sha256 = digest;
    }
}

/// `serde_json` maps are sorted, so the compact form does not depend on the
/// key order or whitespace of the file on disk.
fn receipt_digest(mut receipt: Value) -> String {
    if let Some(stamp) = receipt.get_mut("stamp").and_then(Value::as_object_mut) {
        stamp.remove("receipt_sha256");
    }
    hex_digest(receipt.to_string().as_bytes())
}

/// Returns every reason the receipt in `dir` must be rejected. Empty means pass.
pub fn check(receipt: &Value, dir: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    match receipt.get("stamp").filter(|stamp| stamp.is_object()) {
        None => problems.push("receipt has no integrity stamp".to_string()),
        Some(stamp) => {
            if stamp.get("algorithm").and_then(Value::as_str) != Some(ALGORITHM) {
                problems.push(format!("stamp algorithm is not {ALGORITHM}"));
            }
            let recorded = stamp.get("receipt_sha256").and_then(Value::as_str);
            if recorded != Some(receipt_digest(receipt.clone()).as_str()) {
                problems.push("receipt was modified after build (receipt_sha256 mismatch)".into());
            }
            for (key, file) in [
                ("glb_sha256", "model.glb"),
                ("script_sha256", "script.txt"),
                ("preview_sha256", "four_view.png"),
            ] {
                let Some(expected) = stamp.get(key).and_then(Value::as_str) else {
                    problems.push(format!("stamp records no {file}"));
                    continue;
                };
                match std::fs::read(dir.join(file)) {
                    Err(err) => problems.push(format!("cannot read {file}: {err}")),
                    Ok(bytes) if hex_digest(&bytes) != expected => {
                        problems.push(format!("{file} does not match the stamp ({key} mismatch)"));
                    }
                    Ok(_) => {}
                }
            }
        }
    }
    match receipt.get("blocking_errors").and_then(Value::as_array) {
        None => problems.push("receipt has no blocking_errors list".into()),
        Some(items) => {
            for item in items {
                let text = |key: &str| item.get(key).and_then(Value::as_str).unwrap_or("?");
                problems.push(format!(
                    "blocking error {}: {}",
                    text("code"),
                    text("reason")
                ));
            }
        }
    }
    if receipt.get("ok").and_then(Value::as_bool) != Some(true) {
        problems.push("receipt ok is not true".into());
    }
    problems
}

pub fn run_cli(args: &[String]) -> i32 {
    let mut target = None;
    let mut as_json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => as_json = true,
            flag if flag.starts_with('-') => return usage(&format!("unknown flag '{flag}'")),
            path if target.is_none() => target = Some(PathBuf::from(path)),
            _ => return usage("verify takes one path"),
        }
    }
    let Some(target) = target else {
        return usage("verify requires <out_dir|result.json>");
    };
    let receipt_path = if target.is_dir() {
        target.join("result.json")
    } else {
        target
    };
    let dir = match receipt_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let receipt = std::fs::read(&receipt_path)
        .map_err(|err| format!("cannot read {}: {err}", receipt_path.display()))
        .and_then(|bytes| {
            serde_json::from_slice::<Value>(&bytes)
                .map_err(|err| format!("{} is not JSON: {err}", receipt_path.display()))
        });
    let (run_id, problems) = match &receipt {
        Ok(receipt) => (
            receipt.get("run_id").and_then(Value::as_str),
            check(receipt, dir),
        ),
        Err(err) => (None, vec![err.clone()]),
    };
    let ok = problems.is_empty();
    if as_json {
        let report = json!({
            "ok": ok,
            "run_id": run_id,
            "receipt": receipt_path.display().to_string(),
            "problems": problems,
        });
        println!("{report:#}");
    } else if ok {
        println!("OK verified {}", run_id.unwrap_or("?"));
    } else {
        eprintln!("ERR: verify failed for {}", receipt_path.display());
        for problem in &problems {
            eprintln!("  {problem}");
        }
    }
    i32::from(!ok)
}

fn usage(message: &str) -> i32 {
    eprintln!("ERR: {message}");
    2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::BlockingError;

    fn sealed(tag: &str, blocking: Vec<BlockingError>) -> (PathBuf, Value) {
        let dir = std::env::temp_dir().join(format!("game-sculta-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for file in ["model.glb", "script.txt", "four_view.png"] {
            std::fs::write(dir.join(file), file).unwrap();
        }
        let mut receipt = Receipt::failed("run".into(), 7, blocking);
        receipt.ok = receipt.blocking_errors.is_empty();
        // Values that a parser without exact float round-tripping can shift.
        receipt.metrics.bbox.size = [39.99999910593033, 0.1 + 0.2, 1.0 / 3.0];
        seal(&mut receipt, &dir);
        let text = serde_json::to_string_pretty(&receipt).unwrap();
        (dir, serde_json::from_str(&text).unwrap())
    }

    #[test]
    fn untouched_receipt_passes_and_every_edit_fails() {
        let (dir, receipt) = sealed("clean", Vec::new());
        assert_eq!(check(&receipt, &dir), Vec::<String>::new());

        for (pointer, value) in [
            ("/run_id", json!("other")),
            ("/timing_ms", json!(8)),
            ("/metrics/bbox/size/0", json!(40.0)),
            ("/stamp/glb_sha256", json!(hex_digest(b"swapped"))),
        ] {
            let mut edited = receipt.clone();
            *edited.pointer_mut(pointer).unwrap() = value;
            let problems = check(&edited, &dir);
            assert!(
                problems.iter().any(|p| p.contains("receipt was modified")),
                "{pointer}: {problems:?}"
            );
        }

        for file in ["model.glb", "script.txt", "four_view.png"] {
            std::fs::write(dir.join(file), "tampered").unwrap();
            let problems = check(&receipt, &dir);
            assert!(
                problems.len() == 1 && problems[0].starts_with(file),
                "{file}: {problems:?}"
            );
            std::fs::write(dir.join(file), file).unwrap();
        }

        std::fs::remove_file(dir.join("model.glb")).unwrap();
        assert!(check(&receipt, &dir)[0].starts_with("cannot read model.glb"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn blocking_errors_and_missing_stamp_are_rejected() {
        let blocking = vec![BlockingError::new(
            "non_watertight",
            "mesh is not watertight",
        )];
        let (dir, receipt) = sealed("blocked", blocking);
        assert_eq!(
            check(&receipt, &dir),
            [
                "blocking error non_watertight: mesh is not watertight",
                "receipt ok is not true"
            ]
        );

        let mut unsealed = receipt.clone();
        unsealed.as_object_mut().unwrap().remove("stamp");
        assert!(check(&unsealed, &dir)[0].contains("no integrity stamp"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
