use crate::error::BuildError;
use crate::gate::BlockingError;
use crate::lint::LintWarning;
use crate::verify::Stamp;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct BBox {
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub size: [f64; 3],
}

#[derive(Debug, Clone, Serialize)]
pub struct Artifacts {
    pub glb: Option<String>,
    pub preview: Option<String>,
    pub script: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Metrics {
    pub triangles: u64,
    pub vertices: u64,
    pub bbox: BBox,
    pub pivot_at_bottom_center: bool,
    pub watertight: bool,
    pub connected_components: u32,
    pub floating_parts: Vec<String>,
}

impl Metrics {
    pub fn empty() -> Self {
        Self {
            triangles: 0,
            vertices: 0,
            bbox: BBox {
                min: [0.0, 0.0, 0.0],
                max: [0.0, 0.0, 0.0],
                size: [0.0, 0.0, 0.0],
            },
            pivot_at_bottom_center: false,
            watertight: false,
            connected_components: 0,
            floating_parts: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Receipt {
    pub ok: bool,
    pub run_id: String,
    pub timing_ms: u64,
    pub unit: String,
    pub category: &'static str,
    pub allow_multi_part: bool,
    pub artifacts: Artifacts,
    pub metrics: Metrics,
    pub warnings: Vec<String>,
    pub lint: Vec<LintWarning>,
    /// Same failures as `blocking_errors`, without the codes.
    pub errors: Vec<BuildError>,
    pub blocking_errors: Vec<BlockingError>,
    pub export_check: serde_json::Value,
    pub stamp: Option<Stamp>,
}

impl Receipt {
    pub fn failed(run_id: String, timing_ms: u64, blocking_errors: Vec<BlockingError>) -> Self {
        Self {
            ok: false,
            run_id,
            timing_ms,
            unit: "m".into(),
            category: "prop",
            allow_multi_part: false,
            artifacts: Artifacts {
                glb: None,
                preview: None,
                script: None,
            },
            metrics: Metrics::empty(),
            warnings: Vec::new(),
            lint: Vec::new(),
            errors: blocking_errors.iter().map(BlockingError::to_build_error).collect(),
            blocking_errors,
            export_check: serde_json::Value::Null,
            stamp: None,
        }
    }

    pub fn block(&mut self, error: BlockingError) {
        self.ok = false;
        self.errors.push(error.to_build_error());
        self.blocking_errors.push(error);
    }
}
