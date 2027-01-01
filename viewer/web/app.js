import * as THREE from "three";
import { OrbitControls } from "/vendor/three/examples/jsm/controls/OrbitControls.js";
import { GLTFLoader } from "/vendor/three/examples/jsm/loaders/GLTFLoader.js";
import { RoomEnvironment } from "/vendor/three/examples/jsm/environments/RoomEnvironment.js";
import { loadSculta } from "/sculta-edge.mjs";

const viewport = document.getElementById("viewport");
const statusEl = document.getElementById("status");
const paramsEl = document.getElementById("params");
const scriptEl = document.getElementById("script");
const scriptLinesEl = document.getElementById("script-lines");
const selectorEl = document.getElementById("selector");
const pickMetaEl = document.getElementById("pick-meta");
const warningsEl = document.getElementById("warnings");
const promptEl = document.getElementById("prompt");
const checkNoteEl = document.getElementById("check-note");
const roundSlider = document.getElementById("round-slider");
const roundLabel = document.getElementById("round-label");
const roundNote = document.getElementById("round-note");
const roundViews = document.getElementById("round-views");
const compareViews = document.getElementById("compare-views");
const compareRounds = document.getElementById("compare-rounds");
const modelTitleEl = document.getElementById("model-title");
const modelMetaEl = document.getElementById("model-meta");
const modelListEl = document.getElementById("model-list");
const animClipEl = document.getElementById("anim-clip");
const animPlayEl = document.getElementById("anim-play");
const animTimeEl = document.getElementById("anim-time");
const animTimeLabelEl = document.getElementById("anim-time-label");
const animNoteEl = document.getElementById("anim-note");
const glbFileEl = document.getElementById("glb-file");
const scriptFileEl = document.getElementById("script-file");
const partTreeEl = document.getElementById("part-tree");
const exportCheckEl = document.getElementById("export-check");
const nodeDetailEl = document.getElementById("node-detail");
const errorBannerEl = document.getElementById("error-banner");
const updateNoteEl = document.getElementById("update-note");
const serverVersionEl = document.getElementById("server-version");
const poseAngleEl = document.getElementById("pose-angle");
const poseNoteEl = document.getElementById("pose-note");
const appEl = document.getElementById("app");

let timelineRounds = [];
let currentModelKey = "";
let viewingExternalGlb = false;
let mixer = null;
let animClips = [];
let activeAction = null;
let animPlaying = false;
let animScrubbing = false;
let selectedNode = null;
let localAxes = null;
let pivotMarker = null;
let connectionLine = null;
let defaultPose = new Map();
let hiddenOthers = false;
let lastGlbBytes = null;
let errorLine = 0;
const clock = new THREE.Clock();
const highlightMaterialStore = new Map();

const scene = new THREE.Scene();
scene.background = new THREE.Color(0xd5dbe3);
const camera = new THREE.PerspectiveCamera(45, 1, 0.001, 100);
camera.position.set(0.28, 0.18, 0.36);
const renderer = new THREE.WebGLRenderer({ antialias: true, preserveDrawingBuffer: true });
renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
renderer.outputColorSpace = THREE.SRGBColorSpace;
renderer.toneMapping = THREE.ACESFilmicToneMapping;
renderer.toneMappingExposure = 1.15;
viewport.appendChild(renderer.domElement);
const pmrem = new THREE.PMREMGenerator(renderer);
scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
const controls = new OrbitControls(camera, renderer.domElement);
controls.enableDamping = true;
controls.screenSpacePanning = true;
controls.mouseButtons = { LEFT: THREE.MOUSE.ROTATE, MIDDLE: THREE.MOUSE.DOLLY, RIGHT: THREE.MOUSE.PAN };
scene.add(new THREE.HemisphereLight(0xffffff, 0x8a9098, 1.7));
const key = new THREE.DirectionalLight(0xffffff, 2.4);
key.position.set(0.45, 0.9, 0.55);
scene.add(key);
scene.add(new THREE.DirectionalLight(0xe8eef6, 0.85));
scene.add(new THREE.DirectionalLight(0xffffff, 0.55));
const grid = new THREE.GridHelper(0.6, 12, 0x8b93a0, 0xb7bec8);
grid.name = "ground";
scene.add(grid);
scene.add(new THREE.AxesHelper(0.12));

const raycaster = new THREE.Raycaster();
const pointer = new THREE.Vector2();
const highlightMaterial = new THREE.MeshBasicMaterial({ color: 0xffb020, transparent: true, opacity: 0.55, side: THREE.DoubleSide });
const normalMaterial = new THREE.MeshNormalMaterial();
const wireMaterial = new THREE.MeshBasicMaterial({ color: 0x1f2937, wireframe: true });

let wasmEngine = null;
let wasmNote = "WASM 尚未载入";
let modelRoot = null;
let highlight = null;
let faceIndex = new Map();
let renderMode = "solid";
let currentSelector = "";
let debounceTimer = 0;
let requestSeq = 0;
let pointerDown = null;
let fittedRadius = 0.2;
let modelCenter = new THREE.Vector3();

function resize() {
  const width = viewport.clientWidth;
  const height = Math.max(viewport.clientHeight, 1);
  camera.aspect = width / height;
  camera.updateProjectionMatrix();
  renderer.setSize(width, height, false);
}

function setStatus(text, isError) {
  statusEl.textContent = text;
  statusEl.style.color = isError ? "#b42318" : "#334155";
}

function showErrorBanner(text) {
  if (!text) {
    errorBannerEl.style.display = "none";
    errorBannerEl.textContent = "";
    return;
  }
  errorBannerEl.style.display = "block";
  errorBannerEl.textContent = text;
}

function clearHighlight() {
  if (highlight) {
    scene.remove(highlight);
    highlight.geometry.dispose();
    highlight = null;
  }
}

function fileNameFromPath(path) {
  if (!path) return "";
  const parts = String(path).split("/").filter(Boolean);
  if (parts.length >= 2) return `${parts[parts.length - 2]}/${parts[parts.length - 1]}`;
  return parts[0] || path;
}

function modelKeyFromStatus(status) {
  return status.script_path || status.name || "";
}

function setModelTitle(name) {
  const label = name || "尚未载入模型";
  modelTitleEl.textContent = label;
  document.title = `${label} · Sculta 模型查看器`;
}

function countExportedGlbTriangles(root) {
  let total = 0;
  if (!root) return 0;
  root.traverse((obj) => {
    if (!obj.isMesh || !obj.geometry) return;
    const index = obj.geometry.getIndex();
    const position = obj.geometry.getAttribute("position");
    if (index) total += index.count / 3;
    else if (position) total += position.count / 3;
  });
  return total;
}

function stopAnimation() {
  if (mixer) {
    mixer.stopAllAction();
    mixer = null;
  }
  animClips = [];
  activeAction = null;
  animPlaying = false;
  animScrubbing = false;
  animPlayEl.textContent = "播放";
  animClipEl.innerHTML = "";
  animTimeEl.value = "0";
  animTimeLabelEl.textContent = "0.00 / 0.00 s";
  animNoteEl.textContent = "当前模型没有动画剪辑";
  animClipEl.disabled = true;
  animPlayEl.disabled = true;
  animTimeEl.disabled = true;
}

function clipDuration() {
  return activeAction ? activeAction.getClip().duration : 0;
}

function syncAnimUi() {
  const duration = clipDuration();
  const time = activeAction ? activeAction.time : 0;
  if (!animScrubbing) animTimeEl.value = String(duration ? time / duration : 0);
  animTimeLabelEl.textContent = `${time.toFixed(2)} / ${duration.toFixed(2)} s`;
}

function playClip(index) {
  if (!mixer || !animClips[index]) return;
  mixer.stopAllAction();
  activeAction = mixer.clipAction(animClips[index]);
  activeAction.reset();
  activeAction.setLoop(THREE.LoopRepeat, Infinity);
  activeAction.play();
  animPlaying = true;
  animPlayEl.textContent = "暂停";
  animNoteEl.textContent = `正在播放 ${animClips[index].name || `剪辑 ${index + 1}`}`;
  syncAnimUi();
}

function setupAnimations(clips) {
  stopAnimation();
  animClips = clips || [];
  if (!modelRoot || !animClips.length) return;
  mixer = new THREE.AnimationMixer(modelRoot);
  animClipEl.disabled = false;
  animPlayEl.disabled = false;
  animTimeEl.disabled = false;
  animClips.forEach((clip, index) => {
    const option = document.createElement("option");
    option.value = String(index);
    option.textContent = clip.name || `剪辑 ${index + 1}`;
    animClipEl.append(option);
  });
  playClip(0);
  activeAction.paused = true;
  animPlaying = false;
  animPlayEl.textContent = "播放";
  animNoteEl.textContent = `${animClips.length} 个动画剪辑`;
  syncAnimUi();
}

function clearSelectionOverlay() {
  if (localAxes && localAxes.parent) localAxes.parent.remove(localAxes);
  localAxes = null;
  if (pivotMarker && pivotMarker.parent) pivotMarker.parent.remove(pivotMarker);
  pivotMarker = null;
  for (const [mesh, material] of highlightMaterialStore) {
    mesh.material = material;
  }
  highlightMaterialStore.clear();
  selectedNode = null;
  hiddenOthers = false;
  if (modelRoot) {
    modelRoot.traverse((obj) => {
      obj.visible = true;
    });
  }
  nodeDetailEl.textContent = "尚未选择零件";
}

function clearModel() {
  clearHighlight();
  clearSelectionOverlay();
  stopAnimation();
  clearConnectionLine();
  defaultPose = new Map();
  if (!modelRoot) return;
  scene.remove(modelRoot);
  modelRoot.traverse((obj) => {
    if (obj.isMesh) {
      obj.geometry.dispose();
      const materials = Array.isArray(obj.material) ? obj.material : [obj.material];
      for (const material of materials) material.dispose();
    }
  });
  modelRoot = null;
  partTreeEl.textContent = "尚未载入模型";
}

function fitCamera(object) {
  const box = new THREE.Box3().setFromObject(object);
  const size = box.getSize(new THREE.Vector3());
  modelCenter = box.getCenter(new THREE.Vector3());
  fittedRadius = Math.max(size.length() * 0.5, 0.02);
  const ground = scene.getObjectByName("ground");
  if (ground) ground.position.y = box.min.y;
  setView("iso");
}

function setView(name) {
  const radius = fittedRadius;
  controls.target.copy(modelCenter);
  camera.near = Math.max(radius / 100, 0.0005);
  camera.far = radius * 40;
  const offset = {
    front: new THREE.Vector3(0, 0, radius * 2.6),
    right: new THREE.Vector3(radius * 2.6, 0, 0),
    top: new THREE.Vector3(0, radius * 2.6, 0.001),
    iso: new THREE.Vector3(radius * 1.6, radius * 1.05, radius * 2.1),
  }[name] || new THREE.Vector3(radius * 1.6, radius * 1.05, radius * 2.1);
  camera.position.copy(modelCenter).add(offset);
  camera.up.set(0, 1, 0);
  if (name === "top") camera.up.set(0, 0, -1);
  camera.updateProjectionMatrix();
  controls.minDistance = radius * 0.35;
  controls.maxDistance = radius * 12;
  controls.update();
}

function applyMode(mode) {
  renderMode = mode;
  if (!modelRoot) return;
  modelRoot.traverse((obj) => {
    if (!obj.isMesh || obj.userData.skipMode) return;
    if (!obj.userData.solidMaterial) obj.userData.solidMaterial = obj.material;
    if (mode === "wire") obj.material = wireMaterial;
    else if (mode === "normals") obj.material = normalMaterial;
    else obj.material = obj.userData.solidMaterial;
  });
}

function renderParams(params) {
  paramsEl.innerHTML = "";
  let lastGroup = "";
  for (const param of params || []) {
    const group = param.group || (param.declared ? "参数" : "未声明");
    if (group !== lastGroup) {
      const heading = document.createElement("div");
      heading.className = "param-group";
      heading.textContent = param.declared ? group : `${group}，旧脚本仍显示顶部数值`;
      paramsEl.append(heading);
      lastGroup = group;
    }
    const label = document.createElement("label");
    label.className = "param";
    const name = document.createElement("span");
    const unit = param.unit ? ` ${param.unit}` : "";
    name.textContent = `${param.label || param.name}${unit}`;
    name.title = param.name;
    const slider = document.createElement("input");
    slider.type = "range";
    slider.min = param.min;
    slider.max = param.max;
    slider.step = param.step;
    slider.value = param.value;
    const value = document.createElement("span");
    value.textContent = Number(param.value).toFixed(1);
    slider.addEventListener("input", () => {
      value.textContent = Number(slider.value).toFixed(1);
      scheduleParam(param.name, Number(slider.value));
    });
    label.append(name, slider, value);
    paramsEl.append(label);
  }
}

function scheduleParam(name, value) {
  window.clearTimeout(debounceTimer);
  debounceTimer = window.setTimeout(() => recompute({ set: { [name]: value } }), 50);
}

function syncScriptLines() {
  const lines = (scriptEl.value || "").split("\n");
  scriptLinesEl.innerHTML = lines
    .map((_, index) => {
      const n = index + 1;
      return n === errorLine ? `<span class="bad">${n}</span>` : String(n);
    })
    .join("\n");
}

function jumpToLine(line) {
  errorLine = Number(line) || 0;
  syncScriptLines();
  if (!errorLine) return;
  const lines = scriptEl.value.split("\n");
  let start = 0;
  for (let i = 0; i < errorLine - 1 && i < lines.length; i += 1) start += lines[i].length + 1;
  const end = start + (lines[errorLine - 1] || "").length;
  scriptEl.focus();
  scriptEl.setSelectionRange(start, end);
  const lineHeight = 16.8;
  scriptEl.scrollTop = Math.max(0, (errorLine - 3) * lineHeight);
  scriptLinesEl.scrollTop = scriptEl.scrollTop;
}

function findNodeByName(name) {
  if (!modelRoot || !name) return null;
  let found = null;
  modelRoot.traverse((obj) => {
    if (!found && obj.name === name) found = obj;
  });
  return found;
}

function renderPartTree() {
  partTreeEl.innerHTML = "";
  if (!modelRoot) {
    partTreeEl.textContent = "尚未载入模型";
    return;
  }
  const addNode = (obj, depth) => {
    if (obj.userData && obj.userData.skipMode) return;
    if (obj.isMesh || (obj.name && obj !== modelRoot) || obj.children.length) {
      if (obj !== modelRoot || obj.name) {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "tree-item";
        button.style.paddingLeft = `${8 + depth * 12}px`;
        button.textContent = obj.name || (obj.isMesh ? "未命名网格" : "未命名节点");
        button.dataset.name = obj.name || "";
        button.addEventListener("click", () => selectPart(obj));
        partTreeEl.append(button);
      }
    }
    const nextDepth = obj === modelRoot ? depth : depth + 1;
    for (const child of obj.children) addNode(child, obj === modelRoot ? 0 : nextDepth);
  };
  addNode(modelRoot, 0);
  if (!partTreeEl.children.length) partTreeEl.textContent = "这个导出没有可显示的零件名";
}

function scenePointFromGltf(position) {
  return {
    x: position.x,
    y: -position.z,
    z: position.y,
  };
}

function selectPart(object, hideOthers) {
  if (!object || !modelRoot) return;
  clearSelectionOverlay();
  selectedNode = object;
  object.updateWorldMatrix(true, true);
  const highlightMat = new THREE.MeshBasicMaterial({ color: 0xffb020, transparent: true, opacity: 0.72 });
  object.traverse((child) => {
    if (!child.isMesh) return;
    highlightMaterialStore.set(child, child.material);
    child.material = highlightMat;
  });
  localAxes = new THREE.AxesHelper(Math.max(fittedRadius * 0.35, 0.02));
  localAxes.userData.skipMode = true;
  object.add(localAxes);
  pivotMarker = new THREE.Mesh(
    new THREE.SphereGeometry(Math.max(fittedRadius * 0.025, 0.008), 16, 12),
    new THREE.MeshBasicMaterial({ color: 0x2563eb }),
  );
  pivotMarker.userData.skipMode = true;
  object.add(pivotMarker);
  poseAngleEl.value = "0";
  poseNoteEl.textContent = `正在查看 ${object.name || "未命名"} 的局部轴和枢轴。滑条绕该节点局部轴临时转动。`;
  if (hideOthers) {
    hiddenOthers = true;
    const keep = new Set();
    object.traverse((child) => keep.add(child));
    modelRoot.traverse((child) => {
      if (child.isMesh) child.visible = keep.has(child);
    });
  }
  const world = new THREE.Vector3();
  object.getWorldPosition(world);
  const scenePos = scenePointFromGltf(world);
  const pivot = object.userData && object.userData.pivot ? object.userData.pivot : "";
  const atOrigin = Math.hypot(scenePos.x, scenePos.y, scenePos.z) < 1e-4;
  nodeDetailEl.textContent = [
    `零件 ${object.name || "未命名"}`,
    `场景原点 x=${scenePos.x.toFixed(4)} y=${scenePos.y.toFixed(4)} z=${scenePos.z.toFixed(4)}`,
    atOrigin ? "这个节点的原点在世界原点" : "这个节点的原点不在世界原点",
    pivot ? `导出 pivot ${pivot}` : "导出没有单独的 pivot 标记",
  ].join("\n");
  for (const button of partTreeEl.querySelectorAll("button.tree-item")) {
    button.classList.toggle("active", button.dataset.name === (object.name || ""));
  }
}

function renderExportCheck(check, displayedTriangles) {
  if (!check || (check.ok === false && !check.bbox)) {
    exportCheckEl.textContent = (check && check.error) || "尚未读取 GLB";
    return;
  }
  const size = check.size || (check.bbox && check.bbox.size) || [0, 0, 0];
  const unit = check.unit || "";
  const pivot = check.pivot || {};
  const expected = pivot.expected || [];
  const actual = pivot.actual || [];
  const lines = [
    `来源：${check.source || "final GLB"}`,
    `脚本单位 ${unit}，文件坐标是米`,
    `尺寸 ${Number(size[0]).toFixed(3)} × ${Number(size[1]).toFixed(3)} × ${Number(size[2]).toFixed(3)} ${unit}`,
    check.orientation || "",
    pivot.note || "",
    expected.length === 3
      ? `枢轴期望 (${expected.map((value) => Number(value).toFixed(3)).join(", ")})，实际 (${actual.map((value) => Number(value).toFixed(3)).join(", ")})`
      : "",
    pivot.warning || "",
    check.size_compare && check.size_compare.compared
      ? `源场景尺寸与导出 GLB：${check.size_compare.match ? "一致" : "超出公差"}`
      : "",
    `材质 ${check.materials ?? "—"}`,
    `UV：${(check.uv_channels || []).length ? check.uv_channels.join(", ") : "没有 UV 通道"}`,
    `导出 GLB 三角面 ${check.glb_triangles ?? displayedTriangles}`,
    `引擎三角面 ${check.inspect_triangles ?? "—"}`,
    `动画剪辑 ${check.animation_clips ?? 0}`,
    check.animation_note || "",
  ];
  if (displayedTriangles != null && check.glb_triangles != null && Number(displayedTriangles) !== Number(check.glb_triangles)) {
    lines.push(`屏幕上的网格三角面 ${displayedTriangles}，与服务器 GLB 读回不一致`);
  }
  exportCheckEl.textContent = lines.filter(Boolean).join("\n");
  const box = check.size || size;
  modelMetaEl.textContent = `${unit || "单位未知"} · ${Number(box[0]).toFixed(1)} × ${Number(box[1]).toFixed(1)} × ${Number(box[2]).toFixed(1)} ${unit} · 左键环绕，滚轮缩放，右键平移`;
}

async function refreshModelList() {
  const data = await fetch("/models.json").then((res) => res.json());
  modelListEl.innerHTML = "";
  const placeholder = document.createElement("option");
  placeholder.value = "";
  placeholder.textContent = "选择 models 里的脚本";
  modelListEl.append(placeholder);
  for (const item of data.models || []) {
    const option = document.createElement("option");
    option.value = item.path;
    option.textContent = item.name || item.path;
    modelListEl.append(option);
  }
}

async function recompute(body) {
  const seq = ++requestSeq;
  setStatus("正在重新计算…", false);
  const response = await fetch("/recompute", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  const status = await response.json();
  if (seq !== requestSeq) return;
  if (!status.ok) {
    handleRecomputeError(status);
    return;
  }
  showErrorBanner("");
  errorLine = 0;
  await showStatus(status, modelKeyFromStatus(status) !== currentModelKey);
  currentModelKey = modelKeyFromStatus(status);
  viewingExternalGlb = false;
  pageRevision = status.revision || pageRevision;
}

function handleRecomputeError(status) {
  const lineText = status.line ? `第 ${status.line} 行` : "位置未知";
  const partText = status.part ? ` · 零件 ${status.part}` : "";
  const kept = status.kept ? "视口仍是上一次通过的模型。" : "";
  const message = `${lineText}${partText}：${status.reason || status.error || "计算失败"} ${kept}`.trim();
  showErrorBanner(message);
  setStatus(message, true);
  if (status.script) scriptEl.value = status.script;
  jumpToLine(status.line);
  if (status.part) {
    const node = findNodeByName(status.part);
    if (node) selectPart(node, false);
  }
}

async function showStatus(status, fit) {
  scriptEl.value = status.script || "";
  syncScriptLines();
  renderParams(status.params || []);
  const faces = await fetch("/faces.json").then((res) => res.json());
  faceIndex = new Map();
  for (const face of faces.faces || []) faceIndex.set(`${face.node}#${face.tri}`, face);
  const gltf = await loadViewportModel();
  clearModel();
  modelRoot = gltf.scene;
  scene.add(modelRoot);
  rememberPose(modelRoot);
  drawConnectionLine();
  applyMode(renderMode);
  setupAnimations(gltf.animations || []);
  renderPartTree();
  if (fit) fitCamera(modelRoot);
  const fileName = fileNameFromPath(status.script_path) || status.name || "未命名模型";
  setModelTitle(fileName);
  currentSelector = "";
  selectorEl.textContent = "尚未选择";
  pickMetaEl.textContent = "";
  publishSelector("");
  const warnings = status.warnings || [];
  warningsEl.textContent = warnings.length
    ? warnings.map((item) => `${item.message} @ (${Number(item.x).toFixed(2)}, ${Number(item.y).toFixed(2)}, ${Number(item.z).toFixed(2)})`).join("\n")
    : "没有未声明的漂浮壳体";
  const warningText = warnings.length ? ` · 警告 ${warnings.length}` : "";
  const engineTris = Number(status.triangles) || 0;
  const glbTris = countExportedGlbTriangles(modelRoot);
  compareViewportSize(status.export_check);
  renderExportCheck(status.export_check, glbTris);
  const unitText = status.unit ? ` · ${status.unit}` : "";
  setStatus(
    `${fileName}${unitText} · 引擎 ${Number(status.engine_ms).toFixed(2)} ms · 引擎三角面 ${engineTris} · 导出 GLB 三角面 ${glbTris} · 顶点 ${status.vertices}${warningText} · ${wasmNote}`,
    warnings.length > 0,
  );
}

async function showExternalGlb(name, buffer) {
  const loader = new GLTFLoader();
  lastGlbBytes = buffer;
  const gltf = await loader.parseAsync(buffer, "");
  viewingExternalGlb = true;
  currentModelKey = `glb:${name}`;
  scriptEl.value = "";
  syncScriptLines();
  renderParams([]);
  faceIndex = new Map();
  clearModel();
  modelRoot = gltf.scene;
  scene.add(modelRoot);
  applyMode(renderMode);
  setupAnimations(gltf.animations || []);
  renderPartTree();
  fitCamera(modelRoot);
  setModelTitle(name);
  currentSelector = "";
  selectorEl.textContent = "尚未选择";
  pickMetaEl.textContent = "";
  warningsEl.textContent = "外部 GLB 未做连通性检查";
  wasmNote = "已载入外部 GLB";
  rememberPose(modelRoot);
  drawConnectionLine();
  const glbTris = countExportedGlbTriangles(modelRoot);
  let check = inspectGlbBytes(buffer);
  try {
    const serverCheck = await fetch("/export-check", { method: "POST", body: buffer }).then((res) => res.json());
    if (serverCheck && serverCheck.bbox) check = serverCheck;
  } catch (err) {
    check = inspectGlbBytes(buffer);
  }
  compareViewportSize(check);
  renderExportCheck(check, glbTris);
  setStatus(`${name} · 引擎三角面 — · 导出 GLB 三角面 ${glbTris} · ${wasmNote}`, false);
}

function inspectGlbBytes(buffer) {
  try {
    const bytes = buffer instanceof ArrayBuffer ? new Uint8Array(buffer) : buffer;
    const jsonLen = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength).getUint32(12, true);
    const json = JSON.parse(new TextDecoder().decode(bytes.subarray(20, 20 + jsonLen)));
    const unit = (((json.asset || {}).extras) || {}).sculta_unit || "m";
    const scale = unit === "mm" ? 1000 : unit === "cm" ? 100 : 1;
    let tris = 0;
    const uv = [];
    for (const mesh of json.meshes || []) {
      for (const prim of mesh.primitives || []) {
        const attrs = prim.attributes || {};
        for (const key of Object.keys(attrs)) if (key.startsWith("TEXCOORD_") && !uv.includes(key)) uv.push(key);
        if (prim.indices != null) tris += ((json.accessors || [])[prim.indices] || {}).count / 3 || 0;
        else tris += ((json.accessors || [])[attrs.POSITION] || {}).count / 3 || 0;
      }
    }
    return {
      ok: true,
      source: "屏幕上的 GLB",
      unit,
      size: [0, 0, 0],
      orientation: ((json.asset || {}).extras || {}).sculta_yup
        ? "文件是 Y-up、米。场景 (x, y, z) 写成 glTF (x, z, -y)。"
        : "文件没有声明 sculta_yup。",
      materials: (json.materials || []).length,
      uv_channels: uv,
      glb_triangles: tris,
      animation_clips: (json.animations || []).length,
      animation_note: "剪辑数来自这份 GLB。",
      pivot_note: "外部文件的尺寸以服务器读回为准；这里先报告通道和剪辑。",
    };
  } catch (err) {
    return { ok: false, error: String(err) };
  }
}

async function loadViewportModel() {
  const loader = new GLTFLoader();
  try {
    if (!wasmEngine) wasmEngine = await loadSculta(fetch("/sculta.wasm"));
    const prepared = await fetch("/prepared.sculta").then((res) => {
      if (!res.ok) throw new Error("无法读取待计算脚本");
      return res.text();
    });
    const session = wasmEngine.createSession();
    try {
      const observation = session.eval(prepared, { strict: true });
      if (observation && observation.ok === false) throw new Error(observation.text || "WASM 计算失败");
      const glb = session.exportSceneBytes("glb");
      const bytes = glb instanceof Uint8Array ? glb : new Uint8Array(glb);
      const copy = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
      lastGlbBytes = copy;
      wasmNote = "浏览器 WASM 已计算";
      return loader.parseAsync(copy, "");
    } finally {
      session.free();
    }
  } catch (err) {
    wasmNote = `WASM 未能计算，改用本机导出的 GLB：${err}`;
    const response = await fetch(`/model.glb?ts=${Date.now()}`);
    const copy = await response.arrayBuffer();
    lastGlbBytes = copy;
    return loader.parseAsync(copy, "");
  }
}

function meshNodeName(object) {
  let current = object;
  while (current) {
    if (current.name) return current.name;
    current = current.parent;
  }
  return "";
}

function highlightFace(hit, face) {
  clearHighlight();
  const geometry = hit.object.geometry;
  const position = geometry.getAttribute("position");
  const index = geometry.getIndex();
  const selected = [];
  const triCount = index ? index.count / 3 : position.count / 3;
  for (let tri = 0; tri < triCount; tri += 1) {
    const mapped = faceIndex.get(`${face.node}#${tri}`);
    if (!mapped || mapped.selector !== face.selector) continue;
    for (let corner = 0; corner < 3; corner += 1) {
      const vertex = index ? index.getX(tri * 3 + corner) : tri * 3 + corner;
      selected.push(position.getX(vertex), position.getY(vertex), position.getZ(vertex));
    }
  }
  if (!selected.length) {
    const tri = hit.faceIndex;
    for (let corner = 0; corner < 3; corner += 1) {
      const vertex = index ? index.getX(tri * 3 + corner) : tri * 3 + corner;
      selected.push(position.getX(vertex), position.getY(vertex), position.getZ(vertex));
    }
  }
  const highlightGeometry = new THREE.BufferGeometry();
  highlightGeometry.setAttribute("position", new THREE.Float32BufferAttribute(selected, 3));
  highlight = new THREE.Mesh(highlightGeometry, highlightMaterial);
  highlight.userData.skipMode = true;
  hit.object.updateWorldMatrix(true, false);
  highlight.applyMatrix4(hit.object.matrixWorld);
  scene.add(highlight);
}

function pickAt(event) {
  if (!modelRoot) return;
  const rect = renderer.domElement.getBoundingClientRect();
  pointer.x = ((event.clientX - rect.left) / rect.width) * 2 - 1;
  pointer.y = -((event.clientY - rect.top) / rect.height) * 2 + 1;
  raycaster.setFromCamera(pointer, camera);
  const hits = raycaster.intersectObjects(modelRoot ? [modelRoot] : [], true).filter((hit) => hit.object.isMesh && hit.object.visible);
  if (!hits.length) return;
  const hit = hits[0];
  const node = meshNodeName(hit.object);
  const face = faceIndex.get(`${node}#${hit.faceIndex}`) || { node, part: node, tag: "side", group: "", selector: `${node}.side` };
  currentSelector = face.selector;
  selectorEl.textContent = face.selector;
  pickMetaEl.textContent = face.group ? `零件 ${face.part} · 组 ${face.group} · ${face.tag}` : `零件 ${face.part} · ${face.tag}`;
  highlightFace(hit, face);
  const partNode = findNodeByName(face.part || node);
  if (partNode) selectPart(partNode, false);
  publishSelector(currentSelector);
}

function publishSelector(selector) {
  fetch("/agent/selector", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ selector }),
  }).catch(() => {});
}

renderer.domElement.addEventListener("pointerdown", (event) => {
  pointerDown = { x: event.clientX, y: event.clientY, button: event.button };
});
renderer.domElement.addEventListener("pointerup", (event) => {
  if (!pointerDown || pointerDown.button !== 0 || event.button !== 0) return;
  const dx = event.clientX - pointerDown.x;
  const dy = event.clientY - pointerDown.y;
  pointerDown = null;
  if (dx * dx + dy * dy > 16) return;
  pickAt(event);
});

function renderViews(target, round, prefix) {
  target.innerHTML = "";
  if (!round || !round.ok) return;
  for (const name of ["front", "right", "top", "iso"]) {
    if (!(round.views || []).includes(name)) continue;
    const figure = document.createElement("figure");
    const image = document.createElement("img");
    image.alt = `${prefix}${name}`;
    image.src = `/timeline/${round.id}/${name}.png?ts=${Date.now()}`;
    const caption = document.createElement("figcaption");
    caption.textContent = `${prefix}${{ front: "前视", right: "右视", top: "顶视", iso: "ISO" }[name]}`;
    figure.append(image, caption);
    target.append(figure);
  }
}

function showRound() {
  const index = Number(roundSlider.value) - 1;
  const round = timelineRounds[index];
  if (!round) {
    roundLabel.textContent = "尚无快照";
    roundNote.textContent = "";
    roundViews.innerHTML = "";
    compareViews.innerHTML = "";
    return;
  }
  roundLabel.textContent = `第 ${round.id} 轮 · ${round.ok ? "inspect 通过" : "inspect 拒绝"}`;
  roundNote.textContent = [round.prompt ? `提示词：${round.prompt}` : "", round.llm_note, round.review, round.error].filter(Boolean).join(" ");
  renderViews(roundViews, round, "");
  const previous = timelineRounds[index - 1];
  if (compareRounds.checked && previous) renderViews(compareViews, previous, "上一轮 ");
  else compareViews.innerHTML = "";
}

async function refreshTimeline(selectLast) {
  const data = await fetch("/timeline.json").then((res) => res.json());
  timelineRounds = data.rounds || [];
  roundSlider.max = String(Math.max(timelineRounds.length, 1));
  if (selectLast && timelineRounds.length) roundSlider.value = String(timelineRounds.length);
  showRound();
}

async function captureViews() {
  if (modelRoot) fitCamera(modelRoot);
  const views = {};
  for (const name of ["front", "right", "top", "iso"]) {
    setView(name);
    controls.update();
    renderer.render(scene, camera);
    views[name] = renderer.domElement.toDataURL("image/png");
  }
  setView("iso");
  return views;
}

async function runSelfCheck() {
  setStatus("正在自检…", false);
  const response = await fetch("/self-check", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ prompt: promptEl.value, script: scriptEl.value }),
  });
  const status = await response.json();
  if (!status.ok) {
    checkNoteEl.textContent = status.error || "inspect 未通过";
    handleRecomputeError(status);
    await refreshTimeline(true);
    return;
  }
  await showStatus(status, currentModelKey !== modelKeyFromStatus(status));
  currentModelKey = modelKeyFromStatus(status);
  const saved = await captureViews().then((views) =>
    fetch("/timeline/views", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ id: status.round.id, views }),
    }).then((res) => res.json()),
  );
  checkNoteEl.textContent = [status.round?.llm_note, saved.round?.review || status.round.review].filter(Boolean).join(" ");
  await refreshTimeline(true);
}

document.getElementById("self-check").addEventListener("click", () => runSelfCheck());
roundSlider.addEventListener("input", showRound);
compareRounds.addEventListener("change", showRound);
document.getElementById("restore-round").addEventListener("click", () => {
  const round = timelineRounds[Number(roundSlider.value) - 1];
  if (!round) return;
  promptEl.value = round.prompt || "";
  recompute({ script: round.script });
});
document.getElementById("open-model").addEventListener("click", () => {
  if (!modelListEl.value) {
    setStatus("请先选择一个模型脚本", true);
    return;
  }
  recompute({ path: modelListEl.value });
});
document.getElementById("update-app").addEventListener("click", async () => {
  updateNoteEl.textContent = "正在从 GitHub 拉取…";
  const response = await fetch("/update", { method: "POST" });
  const result = await response.json();
  if (!result.ok) {
    updateNoteEl.textContent = result.error || "更新失败";
    return;
  }
  const kept = (result.kept_user_models || []).join("、") || "没有额外的用户模型目录";
  updateNoteEl.textContent = `已更新 ${result.ref} @ ${result.commit}。替换了 ${(result.replaced || []).join("、")}。保留：${kept}。未替换：${(result.unchanged || []).join("、")}。${result.note || ""}`;
  await refreshModelList();
});
glbFileEl.addEventListener("change", async () => {
  const file = glbFileEl.files && glbFileEl.files[0];
  if (!file) return;
  setStatus(`正在载入 ${file.name}…`, false);
  await showExternalGlb(file.name, await file.arrayBuffer());
});
scriptFileEl.addEventListener("change", async () => {
  const file = scriptFileEl.files && scriptFileEl.files[0];
  if (!file) return;
  const script = await file.text();
  await recompute({ name: file.name, script_path: file.name, script });
});
animClipEl.addEventListener("change", () => playClip(Number(animClipEl.value)));
animPlayEl.addEventListener("click", () => {
  if (!activeAction) return;
  animPlaying = !animPlaying;
  activeAction.paused = !animPlaying;
  if (animPlaying && activeAction.time >= clipDuration()) activeAction.time = 0;
  animPlayEl.textContent = animPlaying ? "暂停" : "播放";
});
animTimeEl.addEventListener("pointerdown", () => {
  animScrubbing = true;
});
animTimeEl.addEventListener("input", () => {
  if (!activeAction) return;
  activeAction.paused = true;
  animPlaying = false;
  animPlayEl.textContent = "播放";
  activeAction.time = Number(animTimeEl.value) * clipDuration();
  mixer.update(0);
  syncAnimUi();
});
animTimeEl.addEventListener("pointerup", () => {
  animScrubbing = false;
});
document.getElementById("recompute").addEventListener("click", () => recompute({ script: scriptEl.value }));
document.getElementById("fit").addEventListener("click", () => {
  if (modelRoot) fitCamera(modelRoot);
});
document.getElementById("fill-viewport").addEventListener("click", () => setViewportFill(true));
document.getElementById("viewport-exit").addEventListener("click", () => setViewportFill(false));
poseAngleEl.addEventListener("input", () => poseSelected(Number(poseAngleEl.value)));
document.getElementById("restore-pose").addEventListener("click", restorePose);
document.getElementById("hide-others").addEventListener("click", () => {
  if (selectedNode) selectPart(selectedNode, true);
});
document.getElementById("show-all").addEventListener("click", () => {
  if (!modelRoot) return;
  modelRoot.traverse((obj) => {
    obj.visible = true;
  });
  hiddenOthers = false;
});
document.getElementById("copy-selector").addEventListener("click", async () => {
  if (!currentSelector) return;
  try {
    await navigator.clipboard.writeText(currentSelector);
    pickMetaEl.textContent = `已复制 ${currentSelector}`;
  } catch (err) {
    pickMetaEl.textContent = `请手动复制：${currentSelector}`;
  }
});
for (const button of document.querySelectorAll("[data-view]")) {
  button.addEventListener("click", () => setView(button.dataset.view));
}
for (const button of document.querySelectorAll("[data-mode]")) {
  button.addEventListener("click", () => applyMode(button.dataset.mode));
}
scriptEl.addEventListener("input", syncScriptLines);
scriptEl.addEventListener("scroll", () => {
  scriptLinesEl.scrollTop = scriptEl.scrollTop;
});
window.addEventListener("keydown", (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
    event.preventDefault();
    recompute({ script: scriptEl.value });
  }
});
window.addEventListener("resize", resize);
resize();
syncScriptLines();

let pageRevision = 0;
let viewerBusy = false;

Promise.all([
  fetch("/status.json").then((res) => res.json()),
  fetch("/version.json").then((res) => res.json()).catch(() => null),
  refreshModelList(),
  refreshTimeline(false),
])
  .then(([status, identity]) => {
    showServerVersion(identity);
    pageRevision = status.revision || 0;
    if (status.empty || !status.script_path) {
      setModelTitle("");
      setStatus("请选择要打开的模型", false);
      return;
    }
    if (!status.ok) {
      handleRecomputeError(status);
      return;
    }
    currentModelKey = modelKeyFromStatus(status);
    return showStatus(status, true);
  })
  .catch((err) => setStatus(String(err), true));

const sampleGlb = new URLSearchParams(location.search).get("glb");
if (sampleGlb && sampleGlb.startsWith("/samples/") && !sampleGlb.includes("..")) {
  fetch(sampleGlb)
    .then((res) => res.arrayBuffer())
    .then((buffer) => showExternalGlb(sampleGlb.split("/").pop(), buffer))
    .then(() => {
      const selectName = new URLSearchParams(location.search).get("select");
      const node = selectName ? findNodeByName(selectName) : null;
      if (node) {
        selectPart(node, false);
        const pose = Number(new URLSearchParams(location.search).get("pose") || "0");
        if (pose) {
          poseAngleEl.value = String(pose);
          poseSelected(pose);
        }
      }
      if (new URLSearchParams(location.search).get("fill") === "1") setViewportFill(true);
    })
    .catch((err) => setStatus(String(err), true));
}

setInterval(async () => {
  if (viewerBusy) return;
  try {
    const status = await fetch("/status.json").then((res) => res.json());
    if (viewingExternalGlb) return;
    if (status.revision == null || status.revision === pageRevision) return;
    viewerBusy = true;
    pageRevision = status.revision;
    if (status.empty || !status.ok) return;
    const nextKey = modelKeyFromStatus(status);
    await showStatus(status, nextKey !== currentModelKey);
    currentModelKey = nextKey;
  } catch (err) {
    setStatus(String(err), true);
  } finally {
    viewerBusy = false;
  }
}, 1000);

function showServerVersion(identity) {
  if (!identity) {
    serverVersionEl.textContent = "未能读取本地服务版本";
    return;
  }
  serverVersionEl.textContent = `已连接 ${identity.name || "Sculta Lab"} ${identity.version || ""} · 提交 ${identity.commit || "unknown"} · ${identity.cwd || identity.root || ""}`;
}

function rememberPose(root) {
  defaultPose = new Map();
  if (!root) return;
  root.traverse((obj) => {
    defaultPose.set(obj, {
      position: obj.position.clone(),
      quaternion: obj.quaternion.clone(),
      scale: obj.scale.clone(),
    });
  });
}

function poseSelected(degrees) {
  if (!selectedNode) return;
  const saved = defaultPose.get(selectedNode);
  if (saved) selectedNode.quaternion.copy(saved.quaternion);
  selectedNode.rotateZ(THREE.MathUtils.degToRad(degrees));
  selectedNode.updateWorldMatrix(true, true);
  poseNoteEl.textContent = `临时姿态 ${degrees.toFixed(0)}°。恢复默认姿态会回到导出时的朝向。`;
}

function restorePose() {
  if (!modelRoot) return;
  modelRoot.traverse((obj) => {
    const saved = defaultPose.get(obj);
    if (!saved) return;
    obj.position.copy(saved.position);
    obj.quaternion.copy(saved.quaternion);
    obj.scale.copy(saved.scale);
  });
  poseAngleEl.value = "0";
  poseNoteEl.textContent = "已恢复默认姿态。";
  if (selectedNode) selectPart(selectedNode, false);
}

function connectionNodes() {
  if (!modelRoot) return [];
  const found = [];
  modelRoot.traverse((obj) => {
    const name = (obj.name || "").toLowerCase();
    const marked = obj.userData && (obj.userData.connect || obj.userData.connection);
    if (marked || name.includes("socket") || name.includes("connect") || name.startsWith("joint")) found.push(obj);
  });
  return found;
}

function clearConnectionLine() {
  if (connectionLine) {
    scene.remove(connectionLine);
    connectionLine.geometry.dispose();
    connectionLine.material.dispose();
    connectionLine = null;
  }
}

function drawConnectionLine() {
  clearConnectionLine();
  const nodes = connectionNodes();
  if (nodes.length < 2) return;
  const geometry = new THREE.BufferGeometry().setFromPoints([new THREE.Vector3(), new THREE.Vector3()]);
  connectionLine = new THREE.Line(geometry, new THREE.LineBasicMaterial({ color: 0x0f766e }));
  connectionLine.userData.skipMode = true;
  connectionLine.userData.ends = [nodes[0], nodes[1]];
  scene.add(connectionLine);
  updateConnectionLine();
}

function updateConnectionLine() {
  if (!connectionLine || !connectionLine.userData.ends) return;
  const [a, b] = connectionLine.userData.ends;
  const pa = new THREE.Vector3();
  const pb = new THREE.Vector3();
  a.getWorldPosition(pa);
  b.getWorldPosition(pb);
  const position = connectionLine.geometry.getAttribute("position");
  position.setXYZ(0, pa.x, pa.y, pa.z);
  position.setXYZ(1, pb.x, pb.y, pb.z);
  position.needsUpdate = true;
}

function compareViewportSize(check) {
  if (!modelRoot || !check || !check.bbox || !check.bbox.size) return;
  modelRoot.updateWorldMatrix(true, true);
  const box = new THREE.Box3().setFromObject(modelRoot);
  const scale = check.unit === "mm" ? 1000 : check.unit === "cm" ? 100 : 1;
  const view = [
    (box.max.x - box.min.x) * scale,
    (box.max.z - box.min.z) * scale,
    (box.max.y - box.min.y) * scale,
  ];
  const size = check.bbox.size;
  const delta = view.map((value, index) => Math.abs(value - Number(size[index])));
  const tol = Math.max(...view, ...size.map(Number), 1) * 0.01;
  check.viewport_size = view;
  check.viewport_delta = delta;
  if (delta.some((value) => value > tol)) {
    check.size_compare = {
      compared: true,
      match: false,
      note: `视口尺寸 ${view.map((value) => value.toFixed(3)).join(" × ")}，导出读回 ${size.map((value) => Number(value).toFixed(3)).join(" × ")}`,
    };
  }
}

function setViewportFill(fill) {
  appEl.classList.toggle("viewport-fill", fill);
  resize();
  if (modelRoot) fitCamera(modelRoot);
}

renderer.setAnimationLoop(() => {
  const dt = clock.getDelta();
  if (mixer && animPlaying) mixer.update(dt);
  if (activeAction && animPlaying && !animScrubbing) syncAnimUi();
  controls.update();
  updateConnectionLine();
  renderer.render(scene, camera);
});
