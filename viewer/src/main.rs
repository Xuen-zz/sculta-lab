mod assembly;
mod bridge;
mod connectivity;
mod faces;
mod model;
mod params;
mod timeline;
mod web;

use bridge::{evaluate, load_script, EvalErr, EvalOk};
use std::fs;
use three_d::egui::{self, FontData, FontDefinitions, FontFamily, TextEdit};
use three_d::*;
use three_d_asset::io::load;
use three_d_asset::{Indices, Positions};

#[derive(Clone, Copy, PartialEq, Eq)]
enum RenderMode {
    Solid,
    Wire,
    Normals,
}

#[derive(Clone, Copy)]
enum StandardView {
    Front,
    Right,
    Top,
    Iso,
}

struct LoadedModel {
    solid: Model<PhysicalMaterial>,
    normals: Model<NormalMaterial>,
    wire: Gm<Mesh, ColorMaterial>,
    aabb: AxisAlignedBoundingBox,
}

struct Status {
    engine_ms: f64,
    triangles: u64,
    vertices: u64,
    inspect_text: String,
    error: bool,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            engine_ms: 0.0,
            triangles: 0,
            vertices: 0,
            inspect_text: "尚未计算".to_string(),
            error: false,
        }
    }
}

fn main() {
    if std::env::args().any(|arg| arg == "--web") {
        web::serve();
        return;
    }

    let window = Window::new(WindowSettings {
        title: "Sculta 模型查看器".to_string(),
        min_size: (1100, 720),
        ..Default::default()
    })
    .expect("无法创建窗口");
    let context = window.gl();

    let mut gui = GUI::new(&context);
    install_cjk_font(gui.context());

    let mut camera = Camera::new_perspective(
        window.viewport(),
        vec3(0.28, 0.18, 0.36),
        vec3(0.0, 0.06, 0.0),
        vec3(0.0, 1.0, 0.0),
        degrees(45.0),
        0.001,
        100.0,
    );
    let mut control = OrbitControl::new(camera.target(), 0.01, 50.0);

    let mut script = load_script("models/vintage-camera/model.sculta").unwrap_or_else(|err| {
        format!("# {err}\nunits(\"mm\")\npart = box(40, 20, 4)\n")
    });
    let mut loaded: Option<LoadedModel> = None;
    let mut status = Status::default();
    let mut mode = RenderMode::Solid;
    let mut pending_eval = true;
    let mut pending_fit = true;
    let mut pending_view: Option<StandardView> = Some(StandardView::Iso);
    let mut grid = make_grid(&context, 0.2, 8);
    let mut axes = Axes::new(&context, 0.004, 0.08);

    window.render_loop(move |mut frame_input| {
        handle_shortcuts(&mut frame_input.events, &mut pending_eval);

        if pending_eval {
            pending_eval = false;
            match evaluate(&script) {
                Ok(ok) => {
                    status = Status {
                        engine_ms: ok.engine_ms,
                        triangles: ok.triangles,
                        vertices: ok.vertices,
                        inspect_text: ok.inspect_text.clone(),
                        error: false,
                    };
                    match load_model(&context, &ok) {
                        Ok(model) => {
                            let size = model.aabb.size();
                            let span = size.x.max(size.y).max(size.z).max(0.05);
                            grid = make_grid(&context, span * 1.6, 10);
                            grid.set_transformation(Mat4::from_translation(vec3(
                                model.aabb.center().x,
                                model.aabb.min().y,
                                model.aabb.center().z,
                            )));
                            axes = Axes::new(&context, span * 0.015, span * 0.35);
                            loaded = Some(model);
                            pending_fit = true;
                        }
                        Err(message) => {
                            status.error = true;
                            status.inspect_text = message;
                        }
                    }
                }
                Err(EvalErr { engine_ms, message }) => {
                    status.engine_ms = engine_ms;
                    status.error = true;
                    status.inspect_text = message;
                }
            }
        }

        let mut load_camera = false;
        let mut load_bike = false;
        let mut viewport_rect = egui::Rect::NOTHING;
        let mut request_fit = false;

        gui.update(
            &mut frame_input.events,
            frame_input.accumulated_time,
            frame_input.viewport,
            frame_input.device_pixel_ratio,
            |ctx| {
                egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("引擎 {:.2} ms", status.engine_ms));
                        ui.separator();
                        ui.label(format!("三角面 {}", status.triangles));
                        ui.separator();
                        ui.label(format!("顶点 {}", status.vertices));
                    });
                    let color = if status.error {
                        egui::Color32::from_rgb(160, 40, 40)
                    } else {
                        egui::Color32::from_rgb(40, 48, 60)
                    };
                    egui::ScrollArea::vertical()
                        .max_height(72.0)
                        .show(ui, |ui| {
                            ui.colored_label(color, &status.inspect_text);
                        });
                });

                egui::SidePanel::left("editor")
                    .resizable(true)
                    .default_width(360.0)
                    .show(ctx, |ui| {
                        ui.heading("Sculta 脚本");
                        ui.horizontal(|ui| {
                            if ui.button("载入复古相机").clicked() {
                                load_camera = true;
                            }
                            if ui.button("载入复古自行车").clicked() {
                                load_bike = true;
                            }
                            if ui.button("重新计算 (Ctrl+S)").clicked() {
                                pending_eval = true;
                            }
                        });
                        ui.label("在编辑器中按 Ctrl+S 重新计算。");
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            ui.add(
                                TextEdit::multiline(&mut script)
                                    .code_editor()
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(32)
                                    .font(egui::TextStyle::Monospace),
                            );
                        });
                    });

                egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("视图");
                        if ui.button("前视").clicked() {
                            pending_view = Some(StandardView::Front);
                        }
                        if ui.button("右视").clicked() {
                            pending_view = Some(StandardView::Right);
                        }
                        if ui.button("顶视").clicked() {
                            pending_view = Some(StandardView::Top);
                        }
                        if ui.button("ISO").clicked() {
                            pending_view = Some(StandardView::Iso);
                        }
                        if ui.button("适配窗口").clicked() {
                            request_fit = true;
                        }
                        ui.separator();
                        ui.label("渲染");
                        ui.selectable_value(&mut mode, RenderMode::Solid, "PBR 实体");
                        ui.selectable_value(&mut mode, RenderMode::Wire, "线框");
                        ui.selectable_value(&mut mode, RenderMode::Normals, "法线");
                    });
                });

                // Leave the leftover rect empty so egui does not claim viewport pointer input.
                viewport_rect = ctx.available_rect();
            },
        );

        if load_camera {
            if let Ok(text) = load_script("models/vintage-camera/model.sculta") {
                script = text;
                pending_eval = true;
            }
        }
        if load_bike {
            if let Ok(text) = load_script("models/vintage-bicycle/model.sculta") {
                script = text;
                pending_eval = true;
            }
        }

        let viewport = viewport_from_rect(
            viewport_rect,
            frame_input.viewport,
            frame_input.device_pixel_ratio,
        );
        camera.set_viewport(viewport);

        if let Some(model) = loaded.as_ref() {
            if let Some(view) = pending_view.take() {
                apply_view(&mut camera, &mut control, model.aabb, view);
                pending_fit = false;
            } else if pending_fit || request_fit {
                fit_camera(&mut camera, &mut control, model.aabb);
                pending_fit = false;
            }
        } else if request_fit {
            pending_fit = true;
        }

        handle_pan(&mut camera, &mut control, &mut frame_input.events);
        control.handle_events(&mut camera, &mut frame_input.events);

        let ambient = AmbientLight::new(&context, 0.55, Srgba::WHITE);
        let key = DirectionalLight::new(&context, 2.2, Srgba::WHITE, vec3(-0.6, -1.0, -0.4));
        let fill = DirectionalLight::new(&context, 0.7, Srgba::WHITE, vec3(0.7, -0.2, 0.6));
        let lights: [&dyn Light; 3] = [&ambient, &key, &fill];

        let screen = frame_input.screen();
        screen.clear(ClearState::color_and_depth(0.95, 0.96, 0.97, 1.0, 1.0));

        if let Some(model) = loaded.as_ref() {
            match mode {
                RenderMode::Solid => {
                    screen.render(&camera, model.solid.into_iter(), &lights);
                }
                RenderMode::Wire => {
                    screen.render(&camera, &model.wire, &lights);
                }
                RenderMode::Normals => {
                    screen.render(&camera, model.normals.into_iter(), &lights);
                }
            }
        }
        screen.render(&camera, &grid, &lights);
        screen.render(&camera, &axes, &lights);
        screen
            .write(|| gui.render())
            .expect("无法绘制界面");

        FrameOutput::default()
    });
}

fn handle_shortcuts(events: &mut [Event], pending_eval: &mut bool) {
    for event in events.iter_mut() {
        if let Event::KeyPress {
            kind: Key::S,
            modifiers,
            handled,
            ..
        } = event
        {
            if modifiers.ctrl || modifiers.command {
                *pending_eval = true;
                *handled = true;
            }
        }
    }
}

fn handle_pan(camera: &mut Camera, control: &mut OrbitControl, events: &mut [Event]) {
    for event in events.iter_mut() {
        if let Event::MouseMotion {
            delta,
            button,
            handled,
            ..
        } = event
        {
            if !*handled && *button == Some(MouseButton::Right) {
                let distance = camera.position().distance(control.target).max(0.01);
                let pan = (-camera.right_direction() * delta.0 + camera.up() * delta.1)
                    * distance
                    * 0.002;
                camera.translate(pan);
                control.target += pan;
                *handled = true;
            }
        }
    }
}

fn viewport_from_rect(rect: egui::Rect, window: Viewport, pixel_ratio: f32) -> Viewport {
    if !rect.is_positive() {
        return window;
    }
    let x = (rect.min.x * pixel_ratio).round() as i32;
    let width = (rect.width() * pixel_ratio).round().max(1.0) as u32;
    let height = (rect.height() * pixel_ratio).round().max(1.0) as u32;
    let y = window.height as i32 - (rect.max.y * pixel_ratio).round() as i32;
    Viewport {
        x,
        y,
        width,
        height,
    }
}

fn load_model(context: &Context, ok: &EvalOk) -> Result<LoadedModel, String> {
    let path = std::env::temp_dir().join("sculta-viewer-current.glb");
    fs::write(&path, &ok.glb).map_err(|err| format!("无法写入临时 GLB：{err}"))?;
    let mut assets = load(&[path.to_str().unwrap()]).map_err(|err| format!("无法读取 GLB：{err}"))?;
    let cpu: CpuModel = assets
        .deserialize("sculta-viewer-current")
        .or_else(|_| assets.deserialize(""))
        .map_err(|err| format!("无法解析 GLB：{err}"))?;

    let solid = Model::<PhysicalMaterial>::new(context, &cpu)
        .map_err(|err| format!("无法创建实体模型：{err}"))?;
    let normals = Model::<NormalMaterial>::new(context, &cpu)
        .map_err(|err| format!("无法创建法线模型：{err}"))?;
    let wire = make_wireframe(context, &cpu)?;
    let mut aabb = AxisAlignedBoundingBox::EMPTY;
    for part in solid.iter() {
        aabb.expand_with_aabb(part.aabb());
    }
    if aabb.is_empty() {
        return Err("模型包围盒为空".to_string());
    }
    Ok(LoadedModel {
        solid,
        normals,
        wire,
        aabb,
    })
}

fn make_wireframe(context: &Context, cpu: &CpuModel) -> Result<Gm<Mesh, ColorMaterial>, String> {
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    for primitive in &cpu.geometries {
        let CpuGeometry::Triangles(mesh) = &primitive.geometry else {
            continue;
        };
        let transform = primitive.transformation;
        let pts = mesh_positions(mesh);
        let tris = mesh_indices(mesh, pts.len());
        for tri in tris.chunks_exact(3) {
            let a = transform_point(transform, pts[tri[0] as usize]);
            let b = transform_point(transform, pts[tri[1] as usize]);
            let c = transform_point(transform, pts[tri[2] as usize]);
            add_edge(&mut positions, &mut indices, a, b);
            add_edge(&mut positions, &mut indices, b, c);
            add_edge(&mut positions, &mut indices, c, a);
        }
    }
    if positions.is_empty() {
        return Err("线框网格为空".to_string());
    }
    let cpu_mesh = CpuMesh {
        positions: Positions::F32(positions),
        indices: Indices::U32(indices),
        ..Default::default()
    };
    Ok(Gm::new(
        Mesh::new(context, &cpu_mesh),
        ColorMaterial {
            color: Srgba::new(30, 36, 44, 255),
            is_transparent: false,
            ..Default::default()
        },
    ))
}

fn add_edge(positions: &mut Vec<Vec3>, indices: &mut Vec<u32>, a: Vec3, b: Vec3) {
    let dir = b - a;
    if dir.magnitude() < 1e-8 {
        return;
    }
    let dir_n = dir.normalize();
    let up = if dir_n.y.abs() < 0.9 {
        vec3(0.0, 1.0, 0.0)
    } else {
        vec3(1.0, 0.0, 0.0)
    };
    let side = dir_n.cross(up).normalize() * 0.00035;
    let start = positions.len() as u32;
    positions.extend_from_slice(&[a + side, a - side, b - side, b + side]);
    indices.extend_from_slice(&[start, start + 1, start + 2, start, start + 2, start + 3]);
}

fn make_grid(context: &Context, half: f32, divisions: i32) -> Gm<Mesh, ColorMaterial> {
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    let step = (half * 2.0) / divisions as f32;
    for i in 0..=divisions {
        let t = -half + step * i as f32;
        add_edge(
            &mut positions,
            &mut indices,
            vec3(-half, 0.0, t),
            vec3(half, 0.0, t),
        );
        add_edge(
            &mut positions,
            &mut indices,
            vec3(t, 0.0, -half),
            vec3(t, 0.0, half),
        );
    }
    let cpu_mesh = CpuMesh {
        positions: Positions::F32(positions),
        indices: Indices::U32(indices),
        ..Default::default()
    };
    Gm::new(
        Mesh::new(context, &cpu_mesh),
        ColorMaterial {
            color: Srgba::new(180, 188, 196, 255),
            ..Default::default()
        },
    )
}

fn mesh_positions(mesh: &CpuMesh) -> Vec<Vec3> {
    mesh.positions.to_f32()
}

fn mesh_indices(mesh: &CpuMesh, vertex_count: usize) -> Vec<u32> {
    match &mesh.indices {
        Indices::U8(values) => values.iter().map(|v| *v as u32).collect(),
        Indices::U16(values) => values.iter().map(|v| *v as u32).collect(),
        Indices::U32(values) => values.clone(),
        Indices::None => (0..vertex_count as u32).collect(),
    }
}

fn transform_point(transform: Mat4, point: Vec3) -> Vec3 {
    (transform * point.extend(1.0)).truncate()
}

fn apply_view(
    camera: &mut Camera,
    control: &mut OrbitControl,
    aabb: AxisAlignedBoundingBox,
    view: StandardView,
) {
    let center = aabb.center();
    let radius = aabb.size().magnitude().max(0.02) * 0.5;
    let distance = fit_distance(radius);
    let eye = match view {
        StandardView::Front => center + vec3(0.0, 0.0, distance),
        StandardView::Right => center + vec3(distance, 0.0, 0.0),
        StandardView::Top => center + vec3(0.0, distance, 0.001),
        StandardView::Iso => center + vec3(distance, distance * 0.75, distance) * 0.72,
    };
    let up = if matches!(view, StandardView::Top) {
        vec3(0.0, 0.0, -1.0)
    } else {
        vec3(0.0, 1.0, 0.0)
    };
    camera.set_view(eye, center, up);
    control.target = center;
    control.min_distance = (radius * 0.15).max(0.005);
    control.max_distance = (radius * 20.0).max(2.0);
}

fn fit_camera(camera: &mut Camera, control: &mut OrbitControl, aabb: AxisAlignedBoundingBox) {
    let center = aabb.center();
    let radius = aabb.size().magnitude().max(0.02) * 0.5;
    let distance = fit_distance(radius);
    let mut direction = camera.position() - control.target;
    if direction.magnitude() < 1e-5 {
        direction = vec3(0.7, 0.45, 0.9);
    }
    camera.set_view(center + direction.normalize() * distance, center, vec3(0.0, 1.0, 0.0));
    control.target = center;
    control.min_distance = (radius * 0.15).max(0.005);
    control.max_distance = (radius * 20.0).max(2.0);
}

fn fit_distance(radius: f32) -> f32 {
    (radius / (22.5f32.to_radians()).tan()).max(0.05) * 1.25
}

fn install_cjk_font(ctx: &egui::Context) {
    let candidates = [
        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = fs::read(path) {
            let mut fonts = FontDefinitions::default();
            fonts
                .font_data
                .insert("cjk".to_owned(), FontData::from_owned(bytes));
            if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
                family.insert(0, "cjk".to_owned());
            }
            if let Some(family) = fonts.families.get_mut(&FontFamily::Monospace) {
                family.insert(0, "cjk".to_owned());
            }
            ctx.set_fonts(fonts);
            break;
        }
    }
}
