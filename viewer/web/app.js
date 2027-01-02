import * as THREE from "three";
import { OrbitControls } from "/vendor/three/examples/jsm/controls/OrbitControls.js";
import { GLTFLoader } from "/vendor/three/examples/jsm/loaders/GLTFLoader.js";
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
const modelMetaEl = document.getElementById("size-badge");
const assetListEl = document.getElementById("asset-list");
const assetSearchEl = document.getElementById("asset-search");
const autoRefreshEl = document.getElementById("auto-refresh");
const animClipEl = document.getElementById("anim-clip");
const animPlayEl = document.getElementById("anim-play");
const animTimeEl = document.getElementById("anim-time");
const animTimeLabelEl = document.getElementById("anim-time-label");
const animNoteEl = document.getElementById("anim-note");
const openFileEl = document.getElementById("open-file");
const openFolderEl = document.getElementById("open-folder");
const partTreeEl = document.getElementById("part-tree");
const exportCheckEl = document.getElementById("export-checks");
const exportDetailEl = document.getElementById("export-detail");
const exportBadgeEl = document.getElementById("export-badge");
const textureDetailEl = document.getElementById("texture-detail");
const textureBadgeEl = document.getElementById("texture-badge");
const triLineEl = document.getElementById("tri-line");
const statusSummaryEl = document.getElementById("status-summary");
const nodeDetailEl = document.getElementById("node-detail");
const partBadgeEl = document.getElementById("part-badge");
const errorBannerEl = document.getElementById("error-banner");
const updateDetailEl = document.getElementById("update-detail");
const serverVersionEl = document.getElementById("server-version");
const poseAngleEl = document.getElementById("pose-angle");
const poseNoteEl = document.getElementById("pose-note");
const appEl = document.getElementById("app");
const scriptDrawerEl = document.getElementById("script-drawer");
const toastEl = document.getElementById("toast");
const toastTextEl = document.getElementById("toast-text");
const updateModalEl = document.getElementById("update-modal");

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
let assetCatalog = { models: [], runs: [] };
let knownRunIds = new Set();
let collapsedParts = new Set();
let hoverNode = null;
let uiMode = "preview";
let scriptHeight = 180;
let assetsPrimed = false;
const clock = new THREE.Clock();
const highlightMaterialStore = new Map();

function buildStudioEnvironment() {
  const studio = new THREE.Scene();
  studio.background = new THREE.Color(0x525a66);

  const addPanel = (w, h, r, g, b, pos, lookAt) => {
    const mat = new THREE.MeshBasicMaterial({ side: THREE.DoubleSide });
    mat.color.setRGB(r, g, b);
    const mesh = new THREE.Mesh(new THREE.PlaneGeometry(w, h), mat);
    mesh.position.set(pos[0], pos[1], pos[2]);
    mesh.lookAt(lookAt[0], lookAt[1], lookAt[2]);
    studio.add(mesh);
  };

  // Enclosing soft studio walls/floor/ceiling so high-metalness vertical faces never reflect black.
  const roomMat = new THREE.MeshBasicMaterial({ color: 0x5c6472, side: THREE.BackSide });
  studio.add(new THREE.Mesh(new THREE.BoxGeometry(26, 16, 26), roomMat));
  addPanel(24, 24, 0.58, 0.62, 0.68, [0, -7.8, 0], [0, 0, 0]);
  addPanel(24, 24, 0.95, 1.00, 1.08, [0, 7.8, 0], [0, 0, 0]);

  // Overhead diffused studio softbox (moderate so white armor stays crisp and unclipped).
  addPanel(9.5, 7.5, 2.2, 2.25, 2.35, [0, 7.2, 0.5], [0, 0, 0]);

  // Warm-neutral front-left key softbox.
  addPanel(7.0, 5.5, 3.6, 3.5, 3.35, [-7.5, 4.2, 7.5], [0, 0.4, 0]);

  // Crisp cool-neutral right-front & right-flank vertical strip softboxes for dark gunmetal facets.
  addPanel(6.5, 6.2, 3.4, 3.65, 4.0, [8.5, 2.2, 5.8], [0, 0.3, 0]);
  addPanel(7.0, 5.2, 2.8, 3.0, 3.3, [9.2, 1.6, -3.5], [0, 0.3, 0]);

  // Rear-left and rear-right rim strips for 360-degree silhouette separation.
  addPanel(7.5, 5.0, 2.6, 2.75, 3.0, [-7.5, 2.8, -7.2], [0, 0.3, 0]);
  addPanel(6.0, 4.5, 2.3, 2.45, 2.65, [3.0, 3.8, -9.2], [0, 0.3, 0]);

  // Low-elevation horizon bounce cards so vertical metallic sides pick up clean gradations.
  addPanel(14.0, 3.4, 1.45, 1.52, 1.62, [0, -0.4, 10.2], [0, 0.2, 0]);
  addPanel(14.0, 3.4, 1.35, 1.42, 1.52, [-10.2, -0.2, 0], [0, 0.2, 0]);
  addPanel(14.0, 3.4, 1.45, 1.52, 1.62, [10.2, -0.2, 0], [0, 0.2, 0]);
  addPanel(14.0, 3.4, 1.30, 1.38, 1.48, [0, -0.4, -10.2], [0, 0.2, 0]);

  return studio;
}

const scene = new THREE.Scene();
scene.background = new THREE.Color(0xd5dbe3);
const camera = new THREE.PerspectiveCamera(45, 1, 0.001, 100);
camera.position.set(0.28, 0.18, 0.36);
const renderer = new THREE.WebGLRenderer({ antialias: true, preserveDrawingBuffer: true });
renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
renderer.outputColorSpace = THREE.SRGBColorSpace;
renderer.toneMapping = THREE.ACESFilmicToneMapping;
renderer.toneMappingExposure = 1.0;
viewport.appendChild(renderer.domElement);
const pmrem = new THREE.PMREMGenerator(renderer);
const studioScene = buildStudioEnvironment();
scene.environment = pmrem.fromScene(studioScene, 0.035).texture;
studioScene.traverse((obj) => {
  if (obj.geometry) obj.geometry.dispose();
  if (obj.material) obj.material.dispose();
});
const controls = new OrbitControls(camera, renderer.domElement);
controls.enableDamping = true;
controls.screenSpacePanning = true;
controls.mouseButtons = { LEFT: THREE.MOUSE.ROTATE, MIDDLE: THREE.MOUSE.DOLLY, RIGHT: THREE.MOUSE.PAN };
scene.add(new THREE.HemisphereLight(0xf6f8fc, 0x626b78, 0.55));
const key = new THREE.DirectionalLight(0xfffaf2, 1.35);
key.position.set(1.6, 2.4, 1.8);
scene.add(key);
const fill = new THREE.DirectionalLight(0xdce8ff, 0.72);
fill.position.set(-2.0, 1.1, 1.5);
scene.add(fill);
const rim = new THREE.DirectionalLight(0xeef4ff, 0.92);
rim.position.set(2.2, 0.9, -1.6);
scene.add(rim);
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
  if (statusSummaryEl) {
    statusSummaryEl.textContent = text;
    statusSummaryEl.style.color = isError ? "#b42318" : "#4b5563";
  }
}

function showToast(text) {
  toastTextEl.textContent = text;
  toastEl.style.display = "block";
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
  if (partBadgeEl) {
    partBadgeEl.textContent = "未选择";
    partBadgeEl.className = "badge";
  }
}

function clearModel() {
  clearHighlight();
  clearSelectionOverlay();
  stopAnimation();
  clearConnectionLine();
  defaultPose = new Map();
  if (modelRoot) {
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
  renderTextureInspect(null, null);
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

function visibleChildren(obj) {
  return (obj.children || []).filter((child) => !(child.userData && child.userData.skipMode));
}

function highlightHover(object) {
  clearHover();
  if (!object || object === selectedNode) return;
  hoverNode = object;
  object.traverse((child) => {
    if (!child.isMesh || highlightMaterialStore.has(child)) return;
    highlightMaterialStore.set(child, child.material);
    child.material = new THREE.MeshBasicMaterial({ color: 0x7aa2d6, transparent: true, opacity: 0.55 });
  });
}

function clearHover() {
  if (!hoverNode) return;
  hoverNode.traverse((child) => {
    if (!child.isMesh || child === selectedNode) return;
    const saved = highlightMaterialStore.get(child);
    if (saved && selectedNode && selectedNode !== hoverNode) {
      const selected = new Set();
      selectedNode.traverse((node) => selected.add(node));
      if (selected.has(child)) return;
    }
    if (saved) {
      child.material = saved;
      highlightMaterialStore.delete(child);
    }
  });
  hoverNode = null;
}

function renderPartTree() {
  partTreeEl.innerHTML = "";
  if (!modelRoot) {
    partTreeEl.textContent = "尚未载入模型";
    return;
  }
  const addNode = (obj, depth) => {
    if (obj.userData && obj.userData.skipMode) return;
    const children = visibleChildren(obj);
    const showSelf = obj !== modelRoot || Boolean(obj.name);
    if (showSelf && (obj.isMesh || obj.name || children.length)) {
      const row = document.createElement("div");
      row.className = "tree-row";
      row.style.paddingLeft = `${depth * 12}px`;
      row.dataset.name = obj.name || "";
      const toggle = document.createElement("button");
      toggle.type = "button";
      toggle.className = "tree-toggle";
      const key = obj.uuid;
      toggle.textContent = children.length ? (collapsedParts.has(key) ? "▸" : "▾") : "";
      toggle.addEventListener("click", (event) => {
        event.stopPropagation();
        if (!children.length) return;
        if (collapsedParts.has(key)) collapsedParts.delete(key);
        else collapsedParts.add(key);
        renderPartTree();
      });
      const name = document.createElement("button");
      name.type = "button";
      name.className = "tree-name tree-item";
      name.textContent = obj.name || (obj.isMesh ? "未命名网格" : "未命名节点");
      name.addEventListener("click", () => selectPart(obj));
      row.append(toggle, name);
      row.addEventListener("mouseenter", () => highlightHover(obj));
      row.addEventListener("mouseleave", () => clearHover());
      if (selectedNode && selectedNode.uuid === obj.uuid) row.classList.add("active");
      partTreeEl.append(row);
    }
    if (collapsedParts.has(obj.uuid)) return;
    const nextDepth = showSelf && obj !== modelRoot ? depth + 1 : depth;
    for (const child of children) addNode(child, obj === modelRoot ? 0 : nextDepth);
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
  partBadgeEl.textContent = object.name || "已选择";
  partBadgeEl.className = "badge ok";
  renderPartTree();
}

function checkRow(label, state, detail, tip) {
  const row = document.createElement("div");
  row.className = "check-row";
  const dot = document.createElement("span");
  dot.className = `dot ${state}`;
  const text = document.createElement("span");
  text.textContent = detail ? `${label} · ${detail}` : label;
  row.append(dot, text);
  if (tip) {
    const hint = document.createElement("span");
    hint.className = "hint";
    hint.textContent = "?";
    hint.title = tip;
    row.append(hint);
  }
  return row;
}

function renderExportCheck(check, displayedTriangles) {
  exportCheckEl.innerHTML = "";
  if (!check || (check.ok === false && !check.bbox)) {
    exportBadgeEl.textContent = "未通过";
    exportBadgeEl.className = "badge bad";
    triLineEl.textContent = (check && check.error) || "尚未读取 GLB";
    triLineEl.className = "tri-line warn";
    exportDetailEl.textContent = "";
    return;
  }
  const size = check.size || (check.bbox && check.bbox.size) || [0, 0, 0];
  const unit = check.unit || "";
  const pivot = check.pivot || {};
  const expected = pivot.expected || [];
  const actual = pivot.actual || [];
  const engineTris = check.inspect_triangles;
  const glbTris = check.glb_triangles ?? displayedTriangles;
  const countsEqual = engineTris == null || Number(engineTris) === 0 || Number(engineTris) === Number(glbTris);
  const screenMatch = displayedTriangles == null || glbTris == null || Number(displayedTriangles) === Number(glbTris);
  triLineEl.textContent = `三角面 引擎 ${engineTris ?? "—"} · 导出 ${glbTris ?? "—"} · 屏幕 ${displayedTriangles ?? "—"}`;
  triLineEl.className = `tri-line ${countsEqual && screenMatch ? "ok" : "warn"}`;
  const sizeState = check.size_compare && check.size_compare.compared
    ? (check.size_compare.match ? "ok" : "bad")
    : "ok";
  exportCheckEl.append(
    checkRow("尺寸", sizeState, `${Number(size[0]).toFixed(1)} × ${Number(size[1]).toFixed(1)} × ${Number(size[2]).toFixed(1)} ${unit}`, check.size_compare && check.size_compare.note),
    checkRow(
      "枢轴",
      pivot.ok === false ? "warn" : "ok",
      pivot.ok === false ? "位置不符" : "通过",
      [pivot.note, expected.length === 3 ? `期望 (${expected.map((value) => Number(value).toFixed(3)).join(", ")})，实际 (${(actual || []).map((value) => Number(value).toFixed(3)).join(", ")})` : "", pivot.warning || ""].filter(Boolean).join("。"),
    ),
    checkRow("朝向", check.sculta_yup === false ? "warn" : "ok", check.sculta_yup === false ? "未声明" : "Y-up", check.orientation || ""),
    checkRow("法线", Number(check.normals_missing_primitives) > 0 ? "warn" : "ok", Number(check.normals_missing_primitives) > 0 ? "有缺失" : "齐全"),
    checkRow("UV", (check.uv_channels || []).length ? "ok" : "warn", (check.uv_channels || []).length ? check.uv_channels.join(", ") : "没有 UV"),
  );
  const passed = check.ok !== false && sizeState !== "bad" && countsEqual && screenMatch;
  exportBadgeEl.textContent = passed ? "通过" : "需查看";
  exportBadgeEl.className = `badge ${passed ? "ok" : "warn"}`;
  exportDetailEl.textContent = [
    `来源：${check.source || "final GLB"}`,
    `脚本单位 ${unit}，文件坐标是米`,
    check.orientation || "",
    pivot.note || "",
    pivot.warning || "",
    `材质 ${check.materials ?? "—"}`,
    `动画剪辑 ${check.animation_clips ?? 0}`,
    check.animation_note || "",
  ].filter(Boolean).join("\n");
  modelMetaEl.textContent = `${unit || "单位未知"} · ${Number(size[0]).toFixed(1)} × ${Number(size[1]).toFixed(1)} × ${Number(size[2]).toFixed(1)} ${unit}`;
}

function assetMatches(item, query) {
  if (!query) return true;
  const hay = `${item.name || ""} ${item.path || ""} ${item.glb || ""} ${item.script || ""} ${(item.glbs || []).join(" ")}`.toLowerCase();
  return hay.includes(query);
}

function renderAssetList() {
  const query = (assetSearchEl.value || "").trim().toLowerCase();
  assetListEl.innerHTML = "";
  const groups = [
    ["models", assetCatalog.models || []],
    ["logs/runs", assetCatalog.runs || []],
  ];
  for (const [title, items] of groups) {
    const shown = items.filter((item) => assetMatches(item, query));
    const group = document.createElement("section");
    group.className = "asset-group";
    const heading = document.createElement("h2");
    heading.textContent = title;
    group.append(heading);
    if (!shown.length) {
      const empty = document.createElement("p");
      empty.className = "asset-path";
      empty.textContent = "没有匹配的资产";
      group.append(empty);
    }
    for (const item of shown) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "asset-item";
      button.dataset.path = item.path || item.glb || item.script || "";
      const name = document.createElement("span");
      name.className = "asset-name";
      name.textContent = item.name || item.path;
      const path = document.createElement("span");
      path.className = "asset-path";
      path.textContent = item.kind === "run" && item.glb ? item.glb : (item.path || "");
      button.append(name, path);
      button.addEventListener("click", () => loadAsset(item));
      group.append(button);
      const glbs = item.glbs || (item.glb ? [item.glb] : []);
      if (item.kind === "run") {
        for (const glbPathValue of glbs) {
          const glbButton = document.createElement("button");
          glbButton.type = "button";
          glbButton.className = "asset-item asset-glb";
          glbButton.dataset.path = glbPathValue;
          const glbName = document.createElement("span");
          glbName.className = "asset-name";
          glbName.textContent = glbPathValue.split("/").pop();
          const glbPath = document.createElement("span");
          glbPath.className = "asset-path";
          glbPath.textContent = glbPathValue;
          glbButton.append(glbName, glbPath);
          glbButton.addEventListener("click", () => loadAsset({
            name: glbPathValue.split("/").pop(),
            path: glbPathValue,
            glb: glbPathValue,
            kind: "glb",
          }));
          group.append(glbButton);
        }
      }
    }
    assetListEl.append(group);
  }
}

async function refreshModelList() {
  const data = await fetch("/assets.json").then((res) => res.json());
  assetCatalog = data;
  const runs = data.runs || [];
  const newest = runs[0];
  const fresh = assetsPrimed && newest && !knownRunIds.has(newest.id);
  for (const run of runs) knownRunIds.add(run.id);
  assetsPrimed = true;
  renderAssetList();
  if (fresh && autoRefreshEl.checked) await loadAsset(newest);
}

async function loadAsset(item) {
  if (!item) return;
  setStatus(`正在载入 ${item.name || item.path}…`, false);
  if (item.kind === "glb" || item.kind === "gltf") {
    const filePath = item.glb || item.path;
    const buffer = await fetch(`/lab-file?path=${encodeURIComponent(filePath)}`).then((res) => {
      if (!res.ok) throw new Error("无法读取模型文件");
      return res.arrayBuffer();
    });
    await showExternalGlb(item.name || filePath, buffer);
    return;
  }
  if (item.kind === "run") {
    if (item.script) {
      const script = await fetch(`/lab-file?path=${encodeURIComponent(item.script)}`).then((res) => res.text());
      await recompute({ name: item.name, script_path: item.script, script });
      return;
    }
    if (item.glb) {
      item = { name: item.glb.split("/").pop(), path: item.glb, glb: item.glb, kind: "glb" };
    }
  }
  if (item.kind === "sculta") {
    await recompute({ path: item.path });
    return;
  }
  if (item.kind === "glb" || item.kind === "gltf") {
    const filePath = item.glb || item.path;
    const buffer = await fetch(`/lab-file?path=${encodeURIComponent(filePath)}`).then((res) => {
      if (!res.ok) throw new Error("无法读取模型文件");
      return res.arrayBuffer();
    });
    await showExternalGlb(item.name || filePath, buffer);
    return;
  }
  const filePath = item.glb || item.path;
  const buffer = await fetch(`/lab-file?path=${encodeURIComponent(filePath)}`).then((res) => {
    if (!res.ok) throw new Error("无法读取模型文件");
    return res.arrayBuffer();
  });
  await showExternalGlb(item.name || filePath, buffer);
}

function encodeDroppedPath(relPath) {
  return String(relPath)
    .split("/")
    .filter(Boolean)
    .map((seg) => encodeURIComponent(seg))
    .join("/");
}

function showDropError(message) {
  const text = String(message || "加载失败");
  showErrorBanner(text);
  setStatus(text, true);
  showToast(text);
}

async function loadZipFile(file) {
  const name = file.name || "archive.zip";
  setStatus(`正在解压并载入 ${name}…`, false);
  const res = await fetch(`/dropped-zip?name=${encodeURIComponent(name)}`, {
    method: "POST",
    body: await file.arrayBuffer(),
  });
  const payload = await res.json().catch(() => ({ ok: false, error: "解压响应无效" }));
  if (!res.ok || !payload.ok) {
    throw new Error(payload.error || `无法加载 ${name}`);
  }
  if (payload.kind === "sculta") {
    await openDroppedScript(payload.name || name, payload.script || "");
    return;
  }
  await openDroppedAsset(payload.kind, payload.entry, payload.name || name);
}

async function loadLocalFile(file) {
  const name = file.name || "未命名";
  const lower = name.toLowerCase();
  showErrorBanner("");
  setStatus(`正在载入 ${name}…`, false);
  if (lower.endsWith(".zip")) {
    await loadZipFile(file);
    return;
  }
  if (lower.endsWith(".sculta")) {
    await recompute({ name, script_path: name, script: await file.text() });
    return;
  }
  if (lower.endsWith(".gltf")) {
    await showExternalGlb(name, await file.text());
    return;
  }
  if (lower.endsWith(".glb")) {
    await showExternalGlb(name, await file.arrayBuffer());
    return;
  }
  showDropError(`不支持的文件 ${name}（支持 .glb、.gltf、.sculta、.zip 或文件夹）`);
}

function pickBundleEntry(entries) {
  const sorted = [...entries].sort((a, b) => a.path.localeCompare(b.path));
  const baseName = (entry) => (entry.path.split("/").pop() || entry.name || "").toLowerCase();
  return (
    sorted.find((e) => baseName(e) === "model.glb") ||
    sorted.find((e) => baseName(e).endsWith(".glb")) ||
    sorted.find((e) => baseName(e).endsWith(".gltf")) ||
    sorted.find((e) => baseName(e) === "model.sculta") ||
    sorted.find((e) => baseName(e).endsWith(".sculta")) ||
    sorted.find((e) => baseName(e).endsWith(".zip")) ||
    null
  );
}

async function loadFileBundle(entries) {
  if (!entries || !entries.length) {
    showDropError("未检测到可加载的文件");
    return;
  }
  showErrorBanner("");
  if (entries.length === 1) {
    await loadLocalFile(entries[0].file);
    return;
  }
  const preferred = pickBundleEntry(entries);
  if (!preferred) {
    showDropError("拖入的内容里没有 .glb、.gltf、.sculta 或 .zip 文件");
    return;
  }
  const lower = preferred.path.toLowerCase();
  const displayName = preferred.path.split("/").pop() || preferred.file.name || "未命名";
  if (lower.endsWith(".zip")) {
    await loadZipFile(preferred.file);
    return;
  }
  if (lower.endsWith(".sculta")) {
    await loadLocalFile(preferred.file);
    return;
  }
  if (lower.endsWith(".glb")) {
    await loadLocalFile(preferred.file);
    return;
  }
  if (lower.endsWith(".gltf")) {
    setStatus(`正在载入 ${displayName} 及附属资源…`, false);
    await fetch("/dropped-reset", { method: "POST" });
    for (const item of entries) {
      const up = await fetch(`/dropped-upload?path=${encodeURIComponent(item.path)}`, {
        method: "POST",
        body: await item.file.arrayBuffer(),
      });
      if (!up.ok) throw new Error(`上传资源 ${item.path} 失败`);
    }
    await openDroppedAsset("gltf", preferred.path, displayName);
    return;
  }
  showDropError(`不支持的文件 ${displayName}`);
}

async function openDroppedScript(name, script) {
  showErrorBanner("");
  setStatus(`正在载入 ${name}…`, false);
  await recompute({ name, script_path: name, script });
}

async function openDroppedAsset(kind, entryPath, displayName) {
  const name = displayName || String(entryPath).split("/").pop() || "model";
  const url = `/dropped/${encodeDroppedPath(entryPath)}`;
  showErrorBanner("");
  setStatus(`正在载入 ${name}…`, false);
  if (kind === "gltf") {
    await showExternalGltfFromUrl(name, url);
    return;
  }
  const res = await fetch(url);
  if (!res.ok) throw new Error(`无法读取 ${name}（HTTP ${res.status}）`);
  const buffer = await res.arrayBuffer();
  await showExternalGlb(name, buffer);
}

window.__scultaSetDragging = (active) => {
  document.body.classList.toggle("dragging", Boolean(active));
};
window.__scultaOpenDropped = (kind, entryPath, displayName) => {
  openDroppedAsset(kind, entryPath, displayName).catch((err) => {
    showDropError(`加载 ${displayName || entryPath} 失败：${err && err.message ? err.message : err}`);
  });
};
window.__scultaOpenDroppedScript = (name, script) => {
  openDroppedScript(name, script).catch((err) => {
    showDropError(`加载脚本 ${name} 失败：${err && err.message ? err.message : err}`);
  });
};
window.__scultaDropError = (message) => {
  showDropError(message);
};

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
  prepareLoadedScene(modelRoot);
  scene.add(modelRoot);
  rememberPose(modelRoot);
  drawConnectionLine();
  applyMode(renderMode);
  renderTextureInspect(modelRoot, lastGlbBytes);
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
    `${fileName}${unitText} · 三角面 ${glbTris} · 顶点 ${status.vertices}${warningText}`,
    warnings.length > 0,
  );
}

async function finalizeExternalGltf(name, gltf, rawBytes, isBinaryGlb) {
  lastGlbBytes = rawBytes;
  viewingExternalGlb = true;
  currentModelKey = `glb:${name}`;
  scriptEl.value = "";
  syncScriptLines();
  renderParams([]);
  faceIndex = new Map();
  clearModel();
  modelRoot = gltf.scene;
  prepareLoadedScene(modelRoot);
  scene.add(modelRoot);
  applyMode(renderMode);
  renderTextureInspect(modelRoot, isBinaryGlb ? lastGlbBytes : null);
  setupAnimations(gltf.animations || []);
  renderPartTree();
  fitCamera(modelRoot);
  setModelTitle(name);
  currentSelector = "";
  selectorEl.textContent = "尚未选择";
  pickMetaEl.textContent = "";
  warningsEl.textContent = "外部 GLB 未做连通性检查";
  wasmNote = isBinaryGlb ? "已载入外部 GLB" : "已载入外部 glTF";
  rememberPose(modelRoot);
  drawConnectionLine();
  const glbTris = countExportedGlbTriangles(modelRoot);
  let check = isBinaryGlb ? inspectGlbBytes(lastGlbBytes) : null;
  if (isBinaryGlb && lastGlbBytes) {
    try {
      const serverCheck = await fetch("/export-check", { method: "POST", body: lastGlbBytes }).then((res) => res.json());
      if (serverCheck && serverCheck.bbox) check = serverCheck;
    } catch (err) {
      check = inspectGlbBytes(lastGlbBytes);
    }
  }
  if (check) {
    compareViewportSize(check);
    renderExportCheck(check, glbTris);
  }
  setStatus(`${name} · 引擎三角面 — · 导出 GLB 三角面 ${glbTris} · ${wasmNote}`, false);
}

async function showExternalGlb(name, buffer) {
  const loader = new GLTFLoader();
  const isString = typeof buffer === "string";
  const rawBytes = isString ? new TextEncoder().encode(buffer).buffer : buffer;
  const gltf = await loader.parseAsync(buffer, "");
  await finalizeExternalGltf(name, gltf, rawBytes, !isString);
}

async function showExternalGltfFromUrl(name, url) {
  const loader = new GLTFLoader();
  const gltf = await loader.loadAsync(url);
  await finalizeExternalGltf(name, gltf, null, false);
}

function textureImageSize(texture) {
  const image = texture && (texture.image || (texture.source && texture.source.data));
  if (!image) return null;
  const width = image.width || image.videoWidth || 0;
  const height = image.height || image.videoHeight || 0;
  if (width > 0 && height > 0) return `${width}×${height}`;
  return null;
}

function meshMaterials(mesh) {
  const source = mesh.userData.solidMaterial || mesh.material;
  return Array.isArray(source) ? source : [source];
}

function prepareLoadedScene(root) {
  if (!root) return;
  root.traverse((obj) => {
    if (!obj.isMesh || !obj.geometry) return;
    const geometry = obj.geometry;
    let usesAoMap = false;
    for (const material of meshMaterials(obj)) {
      if (!material) continue;
      if (material.map) material.map.colorSpace = THREE.SRGBColorSpace;
      if (material.aoMap) {
        usesAoMap = true;
        if (material.aoMap.channel == null) material.aoMap.channel = 0;
      }
      if (material.metalnessMap && material.roughnessMap == null) material.roughnessMap = material.metalnessMap;
      if (material.roughnessMap && material.metalnessMap == null) material.metalnessMap = material.roughnessMap;
      if (material.isMeshStandardMaterial || material.isMeshPhysicalMaterial) {
        material.envMapIntensity = 1.45;
      }
      material.needsUpdate = true;
    }
    // Three.js r160 samples aoMap from uv when channel is 0. Older builds
    // sampled uv2, so copy TEXCOORD_0 onto uv2 when that attribute is missing.
    if (usesAoMap && geometry.attributes.uv && !geometry.attributes.uv2) {
      geometry.setAttribute("uv2", geometry.attributes.uv);
    }
    if (usesAoMap && geometry.attributes.uv1 && !geometry.attributes.uv2) {
      geometry.setAttribute("uv2", geometry.attributes.uv1);
    }
  });
}

function glbChunkView(bytes, offset) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const length = view.getUint32(offset, true);
  const type = view.getUint32(offset + 4, true);
  return { length, type, start: offset + 8, end: offset + 8 + length };
}

function imageSizeFromEncoded(bytes) {
  if (bytes.length >= 24 && bytes[0] === 0x89 && bytes[1] === 0x50 && bytes[2] === 0x4e && bytes[3] === 0x47) {
    const width = (bytes[16] << 24) | (bytes[17] << 16) | (bytes[18] << 8) | bytes[19];
    const height = (bytes[20] << 24) | (bytes[21] << 16) | (bytes[22] << 8) | bytes[23];
    if (width > 0 && height > 0) return `${width}×${height}`;
  }
  if (bytes.length > 4 && bytes[0] === 0xff && bytes[1] === 0xd8) {
    let i = 2;
    while (i + 9 < bytes.length) {
      if (bytes[i] !== 0xff) break;
      const marker = bytes[i + 1];
      const size = (bytes[i + 2] << 8) | bytes[i + 3];
      if (marker >= 0xc0 && marker <= 0xc3) {
        const height = (bytes[i + 5] << 8) | bytes[i + 6];
        const width = (bytes[i + 7] << 8) | bytes[i + 8];
        if (width > 0 && height > 0) return `${width}×${height}`;
      }
      i += 2 + size;
    }
  }
  return null;
}

function inspectGlbTextures(buffer) {
  const empty = {
    embedded: 0,
    resolutions: [],
    baseColor: false,
    metallicRoughness: false,
    occlusion: false,
  };
  if (!buffer) return empty;
  try {
    const bytes = buffer instanceof ArrayBuffer ? new Uint8Array(buffer) : buffer;
    const jsonChunk = glbChunkView(bytes, 12);
    const json = JSON.parse(new TextDecoder().decode(bytes.subarray(jsonChunk.start, jsonChunk.end)));
    let bin = null;
    if (jsonChunk.end + 8 <= bytes.length) {
      const binChunk = glbChunkView(bytes, jsonChunk.end);
      if (binChunk.type === 0x004e4942) bin = bytes.subarray(binChunk.start, binChunk.end);
    }
    const resolutions = [];
    for (const image of json.images || []) {
      let size = null;
      if (image.bufferView != null && bin) {
        const view = (json.bufferViews || [])[image.bufferView] || {};
        const start = view.byteOffset || 0;
        const encoded = bin.subarray(start, start + (view.byteLength || 0));
        size = imageSizeFromEncoded(encoded);
      }
      if (size && !resolutions.includes(size)) resolutions.push(size);
    }
    let baseColor = false;
    let metallicRoughness = false;
    let occlusion = false;
    for (const material of json.materials || []) {
      const pbr = material.pbrMetallicRoughness || {};
      if (pbr.baseColorTexture) baseColor = true;
      if (pbr.metallicRoughnessTexture) metallicRoughness = true;
      if (material.occlusionTexture) occlusion = true;
    }
    return {
      embedded: (json.images || []).length,
      resolutions,
      baseColor,
      metallicRoughness,
      occlusion,
    };
  } catch (err) {
    return empty;
  }
}

function inspectSceneTextures(root) {
  const report = {
    boundTextures: 0,
    resolutions: [],
    baseColor: false,
    metallicRoughness: false,
    occlusion: false,
    aoUv2: false,
  };
  if (!root) return report;
  const seen = new Set();
  root.traverse((obj) => {
    if (!obj.isMesh) return;
    if (obj.geometry && obj.geometry.attributes.uv2) report.aoUv2 = true;
    for (const material of meshMaterials(obj)) {
      if (!material) continue;
      const maps = [material.map, material.metalnessMap, material.roughnessMap, material.aoMap, material.normalMap, material.emissiveMap];
      for (const texture of maps) {
        if (!texture || seen.has(texture.uuid)) continue;
        seen.add(texture.uuid);
        const size = textureImageSize(texture);
        if (size && !report.resolutions.includes(size)) report.resolutions.push(size);
      }
      if (material.map) report.baseColor = true;
      if (material.metalnessMap || material.roughnessMap) report.metallicRoughness = true;
      if (material.aoMap) report.occlusion = true;
    }
  });
  report.boundTextures = seen.size;
  return report;
}

function renderTextureInspect(root, glbBytes) {
  if (!textureDetailEl || !textureBadgeEl) return;
  if (!root) {
    textureBadgeEl.textContent = "未检查";
    textureBadgeEl.className = "badge";
    textureDetailEl.textContent = "尚未载入模型";
    return;
  }
  const glb = inspectGlbTextures(glbBytes);
  const sceneMaps = inspectSceneTextures(root);
  const resolutions = [...new Set([...(glb.resolutions || []), ...(sceneMaps.resolutions || [])])];
  const baseColor = glb.baseColor || sceneMaps.baseColor;
  const metallicRoughness = glb.metallicRoughness || sceneMaps.metallicRoughness;
  const occlusion = glb.occlusion || sceneMaps.occlusion;
  const mapsReady = (!glb.baseColor || sceneMaps.baseColor)
    && (!glb.metallicRoughness || sceneMaps.metallicRoughness)
    && (!glb.occlusion || sceneMaps.occlusion);
  textureBadgeEl.textContent = mapsReady && (baseColor || metallicRoughness || occlusion) ? "已绑定" : (glb.embedded ? "需查看" : "无贴图");
  textureBadgeEl.className = `badge ${mapsReady && (baseColor || metallicRoughness || occlusion) ? "ok" : "warn"}`;
  textureDetailEl.textContent = [
    `嵌入贴图 ${glb.embedded}`,
    `分辨率 ${resolutions.length ? resolutions.join(", ") : "未能读取"}`,
    `基础色贴图 ${baseColor ? "有" : "无"}`,
    `金属粗糙度贴图 ${metallicRoughness ? "有" : "无"}`,
    `遮蔽贴图 ${occlusion ? "有" : "无"}`,
    `材质基础色 ${sceneMaps.baseColor ? "已绑定" : "未绑定"}`,
    `材质金属粗糙度 ${sceneMaps.metallicRoughness ? "已绑定" : "未绑定"}`,
    `材质遮蔽 ${sceneMaps.occlusion ? "已绑定" : "未绑定"}`,
    sceneMaps.occlusion ? `遮蔽 UV2 ${sceneMaps.aoUv2 ? "已补齐" : "使用现有 UV"}` : "",
  ].filter(Boolean).join("\n");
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
document.getElementById("check-update").addEventListener("click", () => {
  updateModalEl.classList.add("open");
});
document.getElementById("update-close").addEventListener("click", () => {
  updateModalEl.classList.remove("open");
});
document.getElementById("toast-close").addEventListener("click", () => {
  toastEl.style.display = "none";
});
document.getElementById("update-app").addEventListener("click", async () => {
  updateDetailEl.textContent = "正在从 GitHub 拉取…";
  const response = await fetch("/update", { method: "POST" });
  const result = await response.json();
  if (!result.ok) {
    updateDetailEl.textContent = result.error || "更新失败";
    showToast(result.error || "更新失败");
    return;
  }
  const kept = (result.kept_user_models || []).join("、") || "没有额外的用户模型目录";
  const detail = `已更新 ${result.ref} @ ${result.commit}。替换了 ${(result.replaced || []).join("、")}。保留：${kept}。未替换：${(result.unchanged || []).join("、")}。${result.note || ""}`;
  updateDetailEl.textContent = detail;
  showToast(`已更新 ${result.ref} @ ${result.commit}`);
  await refreshModelList();
});
openFileEl.addEventListener("change", async () => {
  const file = openFileEl.files && openFileEl.files[0];
  if (!file) return;
  try {
    await loadLocalFile(file);
  } catch (err) {
    showDropError(`打开文件失败：${err && err.message ? err.message : err}`);
  } finally {
    openFileEl.value = "";
  }
});
openFolderEl.addEventListener("change", async () => {
  const files = Array.from(openFolderEl.files || []);
  try {
    const entries = files.map((file) => ({
      path: file.webkitRelativePath || file.name,
      file,
    }));
    await loadFileBundle(entries);
  } catch (err) {
    showDropError(`打开文件夹失败：${err && err.message ? err.message : err}`);
  } finally {
    openFolderEl.value = "";
  }
});
document.getElementById("refresh-assets").addEventListener("click", () => refreshModelList());
assetSearchEl.addEventListener("input", renderAssetList);
document.getElementById("tab-assets").addEventListener("click", () => setSideTab("assets"));
document.getElementById("tab-parts").addEventListener("click", () => setSideTab("parts"));
document.getElementById("mode-preview").addEventListener("click", () => setUiMode("preview"));
document.getElementById("mode-engineering").addEventListener("click", () => setUiMode("engineering"));
document.getElementById("run-script").addEventListener("click", (event) => {
  event.stopPropagation();
  recompute({ script: scriptEl.value });
});
document.getElementById("script-head").addEventListener("click", () => {
  scriptDrawerEl.classList.toggle("collapsed");
  const collapsed = scriptDrawerEl.classList.contains("collapsed");
  scriptDrawerEl.style.height = collapsed ? "28px" : `${scriptHeight}px`;
  document.getElementById("script-state").textContent = collapsed ? "展开" : "收起";
  refitViewport();
});
document.getElementById("export-glb").addEventListener("click", exportCurrentGlb);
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
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "j") {
    event.preventDefault();
    if (uiMode !== "engineering") setUiMode("engineering");
    scriptDrawerEl.classList.toggle("collapsed");
    const collapsed = scriptDrawerEl.classList.contains("collapsed");
    scriptDrawerEl.style.height = collapsed ? "28px" : `${scriptHeight}px`;
    document.getElementById("script-state").textContent = collapsed ? "展开" : "收起";
    refitViewport();
  }
});
window.addEventListener("resize", () => {
  resize();
  if (modelRoot) fitCamera(modelRoot);
});
resize();
syncScriptLines();
setUiMode("preview");
bindDropTarget();
bindScriptResize();
if (new URLSearchParams(location.search).get("drop") === "1") document.body.classList.add("dragging");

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

setInterval(() => {
  if (autoRefreshEl.checked) refreshModelList().catch(() => {});
}, 2000);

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

function refitViewport() {
  resize();
  if (modelRoot) fitCamera(modelRoot);
}

function setUiMode(mode) {
  uiMode = mode;
  appEl.classList.toggle("preview", mode === "preview");
  appEl.classList.toggle("engineering", mode === "engineering");
  document.getElementById("mode-preview").classList.toggle("active", mode === "preview");
  document.getElementById("mode-engineering").classList.toggle("active", mode === "engineering");
  if (mode === "engineering") scriptDrawerEl.style.height = `${scriptHeight}px`;
  refitViewport();
}

function setSideTab(tab) {
  document.getElementById("asset-pane").hidden = tab !== "assets";
  document.getElementById("part-pane").hidden = tab !== "parts";
  document.getElementById("tab-assets").classList.toggle("active", tab === "assets");
  document.getElementById("tab-parts").classList.toggle("active", tab === "parts");
}

async function exportCurrentGlb() {
  if (!lastGlbBytes) {
    showToast("还没有可导出的 GLB");
    return;
  }
  const bytes = lastGlbBytes instanceof ArrayBuffer ? lastGlbBytes : lastGlbBytes.buffer;
  if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.exportGlb) {
    const blob = new Blob([bytes]);
    const buffer = await blob.arrayBuffer();
    const binary = Array.from(new Uint8Array(buffer), (value) => String.fromCharCode(value)).join("");
    window.webkit.messageHandlers.exportGlb.postMessage(btoa(binary));
    return;
  }
  const url = URL.createObjectURL(new Blob([bytes], { type: "model/gltf-binary" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = "model.glb";
  link.click();
  URL.revokeObjectURL(url);
}

async function readEntryFiles(entry, prefix) {
  if (!entry) return [];
  if (entry.isFile) {
    const file = await new Promise((resolve, reject) => entry.file(resolve, reject));
    const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
    return [{ path: rel, file }];
  }
  if (entry.isDirectory) {
    if (entry.name === ".git" || entry.name === "__MACOSX" || entry.name === "node_modules") return [];
    const reader = entry.createReader();
    const all = [];
    while (true) {
      const batch = await new Promise((resolve, reject) => reader.readEntries(resolve, reject));
      if (!batch || !batch.length) break;
      for (const child of batch) {
        const nextPrefix = prefix ? `${prefix}/${entry.name}` : entry.name;
        const sub = await readEntryFiles(child, nextPrefix);
        all.push(...sub);
      }
    }
    return all;
  }
  return [];
}

async function collectDroppedEntries(dataTransfer) {
  if (!dataTransfer) return [];
  const items = Array.from(dataTransfer.items || []);
  const webkitEntries = items
    .map((item) => (typeof item.webkitGetAsEntry === "function" ? item.webkitGetAsEntry() : null))
    .filter(Boolean);
  if (webkitEntries.length) {
    const collected = [];
    for (const entry of webkitEntries) {
      const files = await readEntryFiles(entry, "");
      collected.push(...files);
    }
    if (collected.length) return collected;
  }
  const files = Array.from(dataTransfer.files || []);
  return files.map((file) => ({ path: file.webkitRelativePath || file.name, file }));
}

function bindDropTarget() {
  let depth = 0;
  window.addEventListener("dragenter", (event) => {
    event.preventDefault();
    depth += 1;
    document.body.classList.add("dragging");
  });
  window.addEventListener("dragover", (event) => {
    event.preventDefault();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "copy";
  });
  window.addEventListener("dragleave", (event) => {
    event.preventDefault();
    depth = Math.max(0, depth - 1);
    if (!depth) document.body.classList.remove("dragging");
  });
  window.addEventListener("drop", async (event) => {
    event.preventDefault();
    depth = 0;
    document.body.classList.remove("dragging");
    try {
      const entries = await collectDroppedEntries(event.dataTransfer);
      if (!entries.length) {
        showDropError("未读取到拖入的文件，请尝试点击左上角「打开文件」或重新拖入 .glb / .gltf / .sculta / .zip");
        return;
      }
      await loadFileBundle(entries);
    } catch (err) {
      showDropError(`拖入加载失败：${err && err.message ? err.message : err}`);
    }
  });
}

function bindScriptResize() {
  const handle = document.getElementById("script-resize");
  handle.addEventListener("pointerdown", (event) => {
    event.preventDefault();
    const startY = event.clientY;
    const startHeight = scriptDrawerEl.getBoundingClientRect().height;
    const move = (moveEvent) => {
      scriptHeight = Math.max(96, Math.min(window.innerHeight * 0.45, startHeight + (startY - moveEvent.clientY)));
      scriptDrawerEl.style.height = `${scriptHeight}px`;
      resize();
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      refitViewport();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  });
}

renderer.setAnimationLoop(() => {
  const dt = clock.getDelta();
  if (mixer && animPlaying) mixer.update(dt);
  if (activeAction && animPlaying && !animScrubbing) syncAnimUi();
  controls.update();
  updateConnectionLine();
  renderer.render(scene, camera);
});
