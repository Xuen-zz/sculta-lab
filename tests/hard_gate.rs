//! End-to-end `build` + `verify` against the pinned engine. Build it first:
//! `(cd vendor/sculta && cargo build --release --locked)`.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Lab {
    root: PathBuf,
    engine: PathBuf,
}

impl Lab {
    fn new(tag: &str) -> Self {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
        let engine = repo.join("vendor/sculta/target/release/sculta");
        assert!(
            engine.is_file(),
            "build the pinned engine first: (cd vendor/sculta && cargo build --release --locked)"
        );
        let root =
            std::env::temp_dir().join(format!("game-sculta-it-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::copy(
            repo.join("assets/game_prelude.sculta"),
            root.join("assets/game_prelude.sculta"),
        )
        .unwrap();
        Self { root, engine }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_game-sculta"))
            .args(args)
            .current_dir(&self.root)
            .env("SCULTA_LAB_ROOT", &self.root)
            .env("SCULTA_BIN", &self.engine)
            .output()
            .unwrap()
    }

    /// Builds `script` into `<root>/<name>` and returns the exit code and receipt.
    fn build(&self, name: &str, script: &str, extra: &[&str]) -> (i32, Value) {
        let source = format!("{name}.sculta");
        std::fs::write(self.root.join(&source), script).unwrap();
        let mut args = vec!["build", &source, "--name", name, "--out", name, "--json"];
        args.extend_from_slice(extra);
        let output = self.run(&args);
        let receipt = serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
            panic!("{err}: {}", String::from_utf8_lossy(&output.stderr));
        });
        (output.status.code().unwrap(), receipt)
    }

    fn verify(&self, target: &str) -> (i32, Vec<String>) {
        let output = self.run(&["verify", target, "--json"]);
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        let problems = report["problems"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item.as_str().unwrap().to_string())
            .collect();
        (output.status.code().unwrap(), problems)
    }

    fn copy_of(&self, out: &str, name: &str) -> PathBuf {
        let dir = self.root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        for file in ["model.glb", "script.txt", "four_view.png", "result.json"] {
            std::fs::copy(self.root.join(out).join(file), dir.join(file)).unwrap();
        }
        dir
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn codes(receipt: &Value) -> Vec<&str> {
    receipt["blocking_errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["code"].as_str().unwrap())
        .collect()
}

fn edit_receipt(dir: &Path, edit: impl FnOnce(&mut Value)) {
    let path = dir.join("result.json");
    let mut receipt: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    edit(&mut receipt);
    std::fs::write(path, serde_json::to_vec_pretty(&receipt).unwrap()).unwrap();
}

#[test]
fn clean_build_verifies_and_tampering_fails() {
    let lab = Lab::new("clean");
    let script =
        "units(\"mm\")\npart = box(40, 20, 4, z0=0) | mat(\"body\", color=(0.4, 0.4, 0.5))\n";
    let (code, receipt) = lab.build("clean", script, &["--bake-textures"]);
    assert_eq!(code, 0, "{receipt:#}");
    assert_eq!(receipt["ok"], true);
    assert_eq!(receipt["blocking_errors"], json!([]));
    assert_eq!(receipt["stamp"]["algorithm"], "sha256");
    assert_eq!(receipt["stamp"]["glb_sha256"].as_str().unwrap().len(), 64);

    assert_eq!(lab.verify("clean"), (0, vec![]));
    assert_eq!(lab.verify("clean/result.json"), (0, vec![]));
    let run_dir = format!("logs/runs/{}", receipt["run_id"].as_str().unwrap());
    assert_eq!(lab.verify(&run_dir), (0, vec![]));

    let glb_dir = lab.copy_of("clean", "tampered_glb");
    let mut glb = std::fs::read(glb_dir.join("model.glb")).unwrap();
    *glb.last_mut().unwrap() ^= 1;
    std::fs::write(glb_dir.join("model.glb"), glb).unwrap();
    let (code, problems) = lab.verify("tampered_glb");
    assert_eq!(code, 1);
    assert_eq!(
        problems,
        ["model.glb does not match the stamp (glb_sha256 mismatch)"]
    );

    let receipt_dir = lab.copy_of("clean", "tampered_receipt");
    edit_receipt(&receipt_dir, |receipt| {
        receipt["metrics"]["triangles"] = json!(1)
    });
    let (code, problems) = lab.verify("tampered_receipt");
    assert_eq!(code, 1);
    assert_eq!(
        problems,
        ["receipt was modified after build (receipt_sha256 mismatch)"]
    );

    let script_dir = lab.copy_of("clean", "tampered_script");
    std::fs::write(script_dir.join("script.txt"), "units(\"mm\")\n").unwrap();
    assert_eq!(lab.verify("tampered_script").0, 1);

    let missing_dir = lab.copy_of("clean", "missing_glb");
    std::fs::remove_file(missing_dir.join("model.glb")).unwrap();
    assert_eq!(lab.verify("missing_glb").0, 1);
}

#[test]
fn blocking_errors_fail_build_and_verify() {
    // Transmissive materials are not baked, which keeps these builds fast.
    let lab = Lab::new("blocked");
    let script = "units(\"mm\")\n\
        base = box(10, 10, 10, z0=0) | mat(\"glass\", transmission=0.5)\n\
        stray = box(2, 2, 2, at=(40, 0, 20)) | mat(\"glass\", transmission=0.5)\n";
    let (code, receipt) = lab.build("floating", script, &[]);
    assert_eq!(code, 1, "{receipt:#}");
    assert_eq!(receipt["ok"], false);
    assert_eq!(
        codes(&receipt),
        ["disconnected_components", "floating_parts"]
    );

    let (code, problems) = lab.verify("floating");
    assert_eq!(code, 1);
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(problems[0].starts_with("blocking error disconnected_components"));
    assert!(problems[1].starts_with("blocking error floating_parts"));
    assert_eq!(problems[2], "receipt ok is not true");

    edit_receipt(&lab.root.join("floating"), |receipt| {
        receipt["ok"] = json!(true);
        receipt["errors"] = json!([]);
        receipt["blocking_errors"] = json!([]);
    });
    assert_eq!(
        lab.verify("floating"),
        (
            1,
            vec!["receipt was modified after build (receipt_sha256 mismatch)".to_string()]
        )
    );

    let (code, receipt) = lab.build("multi", script, &["--allow-multi-part"]);
    assert_eq!(code, 0, "{receipt:#}");
    assert_eq!(receipt["allow_multi_part"], true);
    assert_eq!(lab.verify("multi"), (0, vec![]));

    let (code, receipt) = lab.build(
        "unpainted",
        "units(\"in\")\npart = box(4, 2, 1, z0=0)\n",
        &[],
    );
    assert_eq!(code, 1, "{receipt:#}");
    assert_eq!(codes(&receipt), ["missing_texture"]);

    let (code, receipt) = lab.build("broken", "part = box(1, 2, 3)\noops(\n", &[]);
    assert_eq!(code, 1);
    assert_eq!(codes(&receipt)[0], "engine_error");
    assert_eq!(lab.verify("broken").0, 1);
}
