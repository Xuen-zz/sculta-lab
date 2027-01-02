use crate::engine;
use crate::error::collect_engine_errors;
use crate::gate::{self, BlockingError};
use crate::geometry::{self, GeometryReport};
use crate::glb;
use crate::lint;
use crate::paths::{ensure_dir, repo_root, sanitize_asset_name, utc_stamp};
use crate::receipt::{Artifacts, Metrics, Receipt};
use crate::verify;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Weapon,
    ModularEnv,
    Prop,
    Mech,
    Vehicle,
    Architecture,
}

impl Category {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "weapon" => Ok(Self::Weapon),
            "modular_env" => Ok(Self::ModularEnv),
            "prop" => Ok(Self::Prop),
            "mech" => Ok(Self::Mech),
            "vehicle" => Ok(Self::Vehicle),
            "architecture" => Ok(Self::Architecture),
            other => Err(format!(
                "unknown category '{other}' (weapon|modular_env|prop|mech|vehicle|architecture)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Weapon => "weapon",
            Self::ModularEnv => "modular_env",
            Self::Prop => "prop",
            Self::Mech => "mech",
            Self::Vehicle => "vehicle",
            Self::Architecture => "architecture",
        }
    }

    fn max_triangles(self) -> u64 {
        match self {
            Self::Weapon => 80_000,
            Self::Prop => 50_000,
            Self::ModularEnv => 120_000,
            Self::Mech => 150_000,
            Self::Vehicle => 150_000,
            Self::Architecture => 200_000,
        }
    }

    fn max_diagonal_mm(self) -> f64 {
        match self {
            Self::Weapon => 2_000.0,
            Self::Prop => 1_500.0,
            Self::ModularEnv => 8_000.0,
            Self::Mech => 4_000.0,
            Self::Vehicle => 12_000.0,
            Self::Architecture => 50_000.0,
        }
    }

    fn uses_bottom_center_pivot(self) -> bool {
        matches!(
            self,
            Self::ModularEnv | Self::Prop | Self::Mech | Self::Vehicle | Self::Architecture
        )
    }
}

pub struct BuildRequest {
    pub script_path: PathBuf,
    pub script_text: Option<String>,
    pub name: String,
    pub out_dir: PathBuf,
    pub category: Category,
    pub allow_multi_part: bool,
    pub json_stdout: bool,
}

pub fn run_cli(args: &[String]) -> i32 {
    match parse_cli(args) {
        Ok(req) => {
            let receipt = execute(&req);
            if req.json_stdout {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&receipt).unwrap_or_else(|_| "{}".into())
                );
            } else if receipt.ok {
                println!(
                    "OK {} triangles={} components={}",
                    receipt.run_id, receipt.metrics.triangles, receipt.metrics.connected_components
                );
            } else {
                eprintln!("ERR: build failed for {}", receipt.run_id);
                for err in &receipt.blocking_errors {
                    eprintln!("  {}: {}", err.code, err.reason);
                }
            }
            if receipt.ok {
                0
            } else {
                1
            }
        }
        Err(msg) => {
            eprintln!("ERR: {msg}");
            2
        }
    }
}

fn parse_cli(args: &[String]) -> Result<BuildRequest, String> {
    let mut script = None;
    let mut name = None;
    let mut out = None;
    let mut json = false;
    let mut category = Category::Prop;
    let mut allow_multi_part = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--name" => {
                name = Some(need(args, i, "--name")?);
                i += 2;
            }
            "--out" => {
                out = Some(need(args, i, "--out")?);
                i += 2;
            }
            "--json" => {
                json = true;
                i += 1;
            }
            // Every build bakes; the flag is accepted so callers can say so.
            "--bake-textures" => i += 1,
            "--category" => {
                category = Category::parse(&need(args, i, "--category")?)?;
                i += 2;
            }
            "--allow-multi-part" => {
                allow_multi_part = true;
                i += 1;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown flag '{flag}'"));
            }
            path => {
                if script.is_some() {
                    return Err("build takes one script path".into());
                }
                script = Some(path.to_string());
                i += 1;
            }
        }
    }
    let script_path = PathBuf::from(script.ok_or("build requires <script_path>")?);
    let name = sanitize_asset_name(&name.ok_or("build requires --name <asset_name>")?)?;
    let out_dir = PathBuf::from(out.ok_or("build requires --out <output_dir>")?);
    Ok(BuildRequest {
        script_path,
        script_text: None,
        name,
        out_dir,
        category,
        allow_multi_part,
        json_stdout: json,
    })
}

fn need(args: &[String], i: usize, flag: &str) -> Result<String, String> {
    args.get(i + 1)
        .cloned()
        .ok_or_else(|| format!("{flag} requires a value"))
}

pub fn execute(req: &BuildRequest) -> Receipt {
    let started = Instant::now();
    let root = repo_root();
    let stamp = utc_stamp();
    let run_id = format!("{stamp}_{}", req.name);
    let run_dir = root.join("logs/runs").join(&run_id);
    // An interrupted build must not leave an earlier passing receipt behind.
    let _ = std::fs::remove_file(req.out_dir.join("result.json"));
    if let Err(e) = ensure_dir(&run_dir) {
        return finish_fail(req, &run_dir, run_id, started, e, None);
    }
    // Run ids repeat within one second; never judge a previous run's output.
    for name in ["model.glb", "four_view.png", "script.txt"] {
        let _ = std::fs::remove_file(run_dir.join(name));
    }
    if let Err(e) = ensure_dir(&req.out_dir) {
        return finish_fail(req, &run_dir, run_id, started, e, None);
    }

    let script_text = match &req.script_text {
        Some(text) => text.clone(),
        None => match std::fs::read_to_string(&req.script_path) {
            Ok(text) => text,
            Err(e) => {
                return finish_fail(
                    req,
                    &run_dir,
                    run_id,
                    started,
                    format!("cannot read {}: {e}", req.script_path.display()),
                    None,
                );
            }
        },
    };
    let run_script = run_dir.join("script.txt");
    if let Err(e) = std::fs::write(&run_script, &script_text) {
        return finish_fail(
            req,
            &run_dir,
            run_id,
            started,
            format!("cannot write {}: {e}", run_script.display()),
            Some(script_text),
        );
    }

    let run_glb = run_dir.join("model.glb");
    let run_preview = run_dir.join("four_view.png");
    eprintln!(
        "build {} using {}",
        run_id,
        engine::engine_version().unwrap_or_else(|_| "sculta (version unknown)".into())
    );

    let engine_run = match engine::eval_scene(
        &req.script_path,
        &script_text,
        &run_dir,
        &run_glb,
        &run_preview,
    ) {
        Ok(run) => run,
        Err(e) => {
            return finish_fail(req, &run_dir, run_id, started, e, Some(script_text));
        }
    };
    let prelude_lines = engine_run.prelude_lines;
    print_lint_summary(&engine_run.lint_warnings);
    let stdout = String::from_utf8_lossy(&engine_run.output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&engine_run.output.stderr).into_owned();
    if !stderr.trim().is_empty() {
        eprint!("{stderr}");
        if !stderr.ends_with('\n') {
            eprintln!();
        }
    }
    let eval_json = engine::parse_json_stdout(&engine_run.output.stdout);
    let mut engine_errors = collect_engine_errors(&stdout, &stderr, eval_json.as_ref());
    remap_error_lines(&mut engine_errors, prelude_lines);
    let lint_warnings = engine_run.lint_warnings.clone();
    let mut warnings = engine_warnings(eval_json.as_ref(), &stderr);
    for warning in &lint_warnings {
        warnings.push(lint::format_warning(warning));
    }

    let engine_ok = engine_run.output.status.success()
        && eval_json
            .as_ref()
            .and_then(|v| v.get("ok"))
            .and_then(|v| v.as_bool())
            .unwrap_or(engine_run.output.status.success());

    let mut blocking: Vec<BlockingError> = engine_errors
        .into_iter()
        .map(BlockingError::engine)
        .collect();
    if !engine_ok && blocking.is_empty() {
        let output = if stderr.trim().is_empty() {
            &stdout
        } else {
            &stderr
        };
        blocking.push(BlockingError::new("engine_error", output.trim()));
    }

    let mut metrics_triangles = 0u64;
    let mut metrics_vertices = 0u64;
    let mut watertight = false;
    let mut geom: Option<GeometryReport> = None;
    let unit = script_unit(&script_text, eval_json.as_ref());
    let meters = unit_to_meters(&unit);
    if let Some(info) = eval_json.as_ref() {
        let (tris, verts, wt) = eval_part_totals(info);
        metrics_triangles = tris;
        metrics_vertices = verts;
        watertight = wt;
    }

    if run_glb.is_file() {
        if let Ok(inspect) = engine::inspect_glb(&run_glb) {
            if let Some(info) = engine::parse_json_stdout(&inspect.stdout) {
                if let Some(inv) = info.get("invariants") {
                    if let Some(tris) = inv.get("tris").and_then(|v| v.as_u64()) {
                        metrics_triangles = tris;
                    }
                    if let Some(verts) = inv.get("verts").and_then(|v| v.as_u64()) {
                        metrics_vertices = verts;
                    }
                    if let Some(wt) = inv.get("watertight").and_then(|v| v.as_bool()) {
                        watertight = wt;
                    }
                }
            }
        }
        match glb::load_scene_glb(&run_glb, meters) {
            Ok(scene) => {
                let rough = geometry::analyze(&scene, 0.5);
                let tol = geometry::contact_tolerance(meters, Some(&rough.bbox));
                let report = geometry::analyze(&scene, tol);
                if metrics_triangles == 0 {
                    metrics_triangles = report.triangles;
                }
                if metrics_vertices == 0 {
                    metrics_vertices = report.vertices;
                }
                blocking.extend(gate::check_bounds(&scene, &report));
                geom = Some(report);
            }
            Err(e) => blocking.push(BlockingError::new(
                "geometry_unreadable",
                format!("geometry read failed: {e}"),
            )),
        }
    }

    if let Some(report) = &geom {
        apply_category(
            req.category,
            report,
            meters,
            watertight,
            &mut warnings,
            &mut blocking,
        );
        gate::check_topology(report, req.allow_multi_part, &mut warnings, &mut blocking);
    }

    if !watertight && run_glb.is_file() {
        blocking.push(BlockingError::new(
            "non_watertight",
            "mesh is not watertight",
        ));
    }

    let export_check = if run_glb.is_file() {
        crate::export_check::from_glb_path(
            &run_glb,
            metrics_triangles,
            geom.as_ref().map(|report| report.bbox.size),
            &script_text,
        )
    } else {
        serde_json::Value::Null
    };
    if export_check.get("ok").and_then(Value::as_bool) == Some(false) {
        let reason = match export_check.get("error").and_then(Value::as_str) {
            Some(error) => error.to_string(),
            None => format!(
                "source scene size and exported GLB size differ beyond tolerance: {}",
                export_check["size_compare"]
            ),
        };
        blocking.push(BlockingError::new("export_check_failed", reason));
    }
    if let Some(warning) = export_check
        .pointer("/pivot/warning")
        .and_then(|value| value.as_str())
    {
        warnings.push(warning.to_string());
    }

    if run_glb.is_file() {
        match std::fs::read(&run_glb) {
            Ok(bytes) => blocking.extend(gate::check_textures(&bytes)),
            Err(e) => blocking.push(BlockingError::new(
                "io_error",
                format!("cannot read {}: {e}", run_glb.display()),
            )),
        }
    }
    if engine_ok {
        for path in [&run_glb, &run_preview] {
            if !path.is_file() {
                blocking.push(BlockingError::new(
                    "missing_artifact",
                    format!("engine did not write {}", path.display()),
                ));
            }
        }
    }

    let receipt = Receipt {
        ok: blocking.is_empty(),
        run_id: run_id.clone(),
        timing_ms: started.elapsed().as_millis() as u64,
        unit: unit.clone(),
        category: req.category.as_str(),
        allow_multi_part: req.allow_multi_part,
        artifacts: Artifacts {
            glb: run_glb.is_file().then(|| "model.glb".to_string()),
            preview: run_preview.is_file().then(|| "four_view.png".to_string()),
            script: run_script.is_file().then(|| "script.txt".to_string()),
        },
        metrics: geom
            .as_ref()
            .map(|g| Metrics {
                triangles: if metrics_triangles > 0 {
                    metrics_triangles
                } else {
                    g.triangles
                },
                vertices: if metrics_vertices > 0 {
                    metrics_vertices
                } else {
                    g.vertices
                },
                bbox: g.bbox.clone(),
                pivot_at_bottom_center: g.pivot_at_bottom_center,
                watertight,
                connected_components: g.connected_components,
                floating_parts: g.floating_parts.clone(),
            })
            .unwrap_or_else(Metrics::empty),
        warnings,
        lint: lint_warnings,
        errors: blocking.iter().map(BlockingError::to_build_error).collect(),
        blocking_errors: blocking,
        export_check,
        stamp: None,
    };
    publish(req, &run_dir, receipt)
}

/// Copies the run outputs to `--out`, stamps the receipt, and writes `result.json`.
fn publish(req: &BuildRequest, run_dir: &Path, mut receipt: Receipt) -> Receipt {
    let _ = ensure_dir(&req.out_dir);
    for name in ["model.glb", "four_view.png", "script.txt"] {
        let source = run_dir.join(name);
        if !source.is_file() {
            continue;
        }
        if let Err(e) = std::fs::copy(&source, req.out_dir.join(name)) {
            receipt.block(BlockingError::new(
                "io_error",
                format!("cannot copy {name} to {}: {e}", req.out_dir.display()),
            ));
        }
    }
    for dir in [run_dir, req.out_dir.as_path()] {
        verify::seal(&mut receipt, run_dir);
        let text = serde_json::to_string_pretty(&receipt).unwrap_or_default();
        let path = dir.join("result.json");
        if let Err(e) = std::fs::write(&path, text) {
            receipt.block(BlockingError::new(
                "io_error",
                format!("cannot write {}: {e}", path.display()),
            ));
        }
    }
    receipt
}

fn finish_fail(
    req: &BuildRequest,
    run_dir: &Path,
    run_id: String,
    started: Instant,
    reason: String,
    script_text: Option<String>,
) -> Receipt {
    if let Some(text) = &script_text {
        let _ = std::fs::write(run_dir.join("script.txt"), text);
    }
    let mut receipt = Receipt::failed(
        run_id,
        started.elapsed().as_millis() as u64,
        vec![BlockingError::new("setup_failed", reason)],
    );
    receipt.category = req.category.as_str();
    receipt.allow_multi_part = req.allow_multi_part;
    if run_dir.join("script.txt").is_file() {
        receipt.artifacts.script = Some("script.txt".to_string());
    }
    if let Some(text) = script_text {
        receipt.unit = script_unit(&text, None);
    }
    publish(req, run_dir, receipt)
}

fn remap_error_lines(errors: &mut [crate::error::BuildError], prelude_lines: u32) {
    for err in errors {
        err.line = engine::remap_user_line(err.line, prelude_lines);
    }
}

pub fn run_lint_cli(args: &[String]) -> i32 {
    let Some(path) = args.first() else {
        eprintln!("ERR: lint requires <script_path>");
        return 2;
    };
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("ERR: cannot read {path}: {e}");
            return 2;
        }
    };
    let warnings = lint::lint_script(&text);
    println!(
        "{}",
        serde_json::to_string_pretty(&warnings).unwrap_or_else(|_| "[]".into())
    );
    0
}

fn print_lint_summary(warnings: &[crate::lint::LintWarning]) {
    eprintln!("lint {} warning(s)", warnings.len());
    for warning in warnings {
        eprintln!("  {}", lint::format_warning(warning));
    }
}

fn engine_warnings(json: Option<&Value>, stderr: &str) -> Vec<String> {
    let mut warnings = Vec::new();
    if let Some(arr) = json
        .and_then(|v| v.get("warnings"))
        .and_then(|v| v.as_array())
    {
        for item in arr {
            if let Some(s) = item.as_str() {
                warnings.push(s.to_string());
            }
        }
    }
    for line in stderr.lines() {
        let t = line.trim();
        if t.starts_with("WARN:") || t.starts_with("NOTE:") {
            warnings.push(t.to_string());
        }
    }
    warnings
}

fn script_unit(script: &str, eval_json: Option<&Value>) -> String {
    if let Some(unit) = eval_json
        .and_then(|v| v.get("unit"))
        .and_then(|v| v.as_str())
    {
        return unit.to_string();
    }
    if let Some(text) = eval_json
        .and_then(|v| v.get("text"))
        .and_then(|v| v.as_str())
    {
        if let Some(unit) = text.split("unit=").nth(1) {
            let unit = unit
                .split(|c: char| !c.is_ascii_alphabetic())
                .next()
                .unwrap_or("");
            if !unit.is_empty() {
                return unit.to_string();
            }
        }
    }
    for line in script.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("units(") {
            let unit = rest
                .trim()
                .trim_start_matches('"')
                .trim_start_matches('\'')
                .split(|c| c == '"' || c == '\'' || c == ')')
                .next()
                .unwrap_or("m");
            return unit.to_string();
        }
    }
    "m".into()
}

fn unit_to_meters(unit: &str) -> f64 {
    match unit {
        "mm" => 0.001,
        "cm" => 0.01,
        "um" => 0.000_001,
        "in" => 0.0254,
        "ft" => 0.3048,
        _ => 1.0,
    }
}

fn eval_part_totals(value: &Value) -> (u64, u64, bool) {
    let Some(parts) = value.get("parts").and_then(|v| v.as_object()) else {
        return (0, 0, false);
    };
    if parts.is_empty() {
        return (0, 0, false);
    }
    let mut tris = 0u64;
    let mut verts = 0u64;
    let mut watertight = true;
    for part in parts.values() {
        tris += part.get("tris").and_then(|v| v.as_u64()).unwrap_or(0);
        verts += part.get("verts").and_then(|v| v.as_u64()).unwrap_or(0);
        watertight &= part
            .get("watertight")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
    }
    (tris, verts, watertight)
}

fn apply_category(
    category: Category,
    report: &GeometryReport,
    meters: f64,
    watertight: bool,
    warnings: &mut Vec<String>,
    blocking: &mut Vec<BlockingError>,
) {
    if report.triangles > category.max_triangles() {
        blocking.push(BlockingError::new(
            "triangle_budget",
            format!(
                "category {} allows at most {} triangles, got {}",
                category.as_str(),
                category.max_triangles(),
                report.triangles
            ),
        ));
    }
    let diag_scene =
        (report.bbox.size[0].powi(2) + report.bbox.size[1].powi(2) + report.bbox.size[2].powi(2))
            .sqrt();
    let diag_mm = diag_scene * meters * 1000.0;
    if diag_mm > category.max_diagonal_mm() {
        warnings.push(format!(
            "category {} expects bbox diagonal <= {} mm, got {:.1} mm",
            category.as_str(),
            category.max_diagonal_mm(),
            diag_mm
        ));
    }
    if !watertight {
        warnings.push(format!(
            "category {} expects a watertight solid",
            category.as_str()
        ));
    }
    if category == Category::Weapon {
        if !report.weapon_pivot_ok {
            warnings.push(report.weapon_pivot_note.clone());
        }
    } else if category.uses_bottom_center_pivot() && !report.pivot_at_bottom_center {
        warnings.push(format!(
            "category {} expects the pivot at the bottom centre (min Z near 0, XY centre near origin)",
            category.as_str()
        ));
    }
}
