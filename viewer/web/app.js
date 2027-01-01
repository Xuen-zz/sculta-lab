import * as THREE from "three";
import { OrbitControls } from "/vendor/three/examples/jsm/controls/OrbitControls.js";
import { GLTFLoader } from "/vendor/three/examples/jsm/loaders/GLTFLoader.js";
import { RoomEnvironment } from "/vendor/three/examples/jsm/environments/RoomEnvironment.js";
import { loadSculta } from "/sculta-edge.mjs";

const viewport = document.getElementById("viewport");
const statusEl = document.getElementById("status");
const paramsEl = document.getElementById("params");
const scriptEl = document.getElementById("script");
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
const animClipEl = document.getElementById("anim-clip");
const animPlayEl = document.getElementById("anim-play");
const animTimeEl = document.getElementById("anim-time");
const animTimeLabelEl = document.getElementById("anim-time-label");
const animNoteEl = document.getElementById("anim-note");
const glbFileEl = document.getElementById("glb-file");
let timelineRounds = [];
let currentModelKey = "";
let viewingExternalGlb = false;
let mixer = null;
let animClips = [];
let activeAction = null;
let animPlaying = false;
let animScrubbing = false;
const clock = new THREE.Clock();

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
controls.enableRotate = true;
controls.enableZoom = true;
controls.enablePan = true;
controls.screenSpacePanning = true;
controls.mouseButtons = {
  LEFT: THREE.MOUSE.ROTATE,
  MIDDLE: THREE.MOUSE.DOLLY,
  RIGHT: THREE.MOUSE.PAN,
};

scene.add(new THREE.HemisphereLight(0xffffff, 0x8a9098, 1.7));
const key = new THREE.DirectionalLight(0xffffff, 2.4);
key.position.set(0.45, 0.9, 0.55);
scene.add(key);
const fill = new THREE.DirectionalLight(0xe8eef6, 0.85);
fill.position.set(-0.55, 0.25, -0.35);
scene.add(fill);
const rim = new THREE.DirectionalLight(0xffffff, 0.55);
rim.position.set(0.1, 0.35, -0.7);
scene.add(rim);

const grid = new THREE.GridHelper(0.6, 12, 0x8b93a0, 0xb7bec8);
grid.name = "ground";
scene.add(grid);
scene.add(new THREE.AxesHelper(0.12));

const raycaster = new THREE.Raycaster();
const pointer = new THREE.Vector2();
const highlightMaterial = new THREE.MeshBasicMaterial({
  color: 0xffb020,
  transparent: true,
  opacity: 0.55,
  side: THREE.DoubleSide,
  depthTest: true,
});
const normalMaterial = new THREE.MeshNormalMaterial();
const wireMaterial = new THREE.MeshBasicMaterial({
  color: 0x1f2937,
  wireframe: true,
});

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
  animTimeEl.min = "0";
  animTimeEl.max = "1";
  animTimeEl.value = "0";
  animTimeLabelEl.textContent = "0.00 / 0.00 s";
  animNoteEl.textContent = "当前模型没有动画剪辑";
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
  activeAction.clampWhenFinished = false;
  activeAction.play();
  animPlaying = true;
  animPlayEl.textContent = "暂停";
  animTimeEl.max = "1";
  animNoteEl.textContent = `正在播放 ${animClips[index].name || `剪辑 ${index + 1}`}`;
  syncAnimUi();
}

function setupAnimations(clips) {
  stopAnimation();
  animClips = clips || [];
  if (!modelRoot || !animClips.length) {
    animClipEl.disabled = true;
    animPlayEl.disabled = true;
    animTimeEl.disabled = true;
    return;
  }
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
  animClipEl.value = "0";
  playClip(0);
  activeAction.paused = true;
  animPlaying = false;
  animPlayEl.textContent = "播放";
  animNoteEl.textContent = `${animClips.length} 个动画剪辑`;
  syncAnimUi();
}

function clearModel() {
  clearHighlight();
  stopAnimation();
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
  for (const param of params || []) {
    const label = document.createElement("label");
    label.className = "param";
    const name = document.createElement("span");
    name.textContent = param.name;
    const slider = document.createElement("input");
    slider.type = "range";
    slider.min = param.min;
    slider.max = param.max;
    slider.step = param.step;
    slider.value = param.value;
    slider.dataset.name = param.name;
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
  debounceTimer = window.setTimeout(() => {
    recompute({ set: { [name]: value } });
  }, 50);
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
    setStatus(status.error || "计算失败", true);
    return;
  }
  await showStatus(status, modelKeyFromStatus(status) !== currentModelKey);
  currentModelKey = modelKeyFromStatus(status);
  viewingExternalGlb = false;
  pageRevision = status.revision || pageRevision;
}

async function showStatus(status, fit) {
  scriptEl.value = status.script || "";
  renderParams(status.params || []);
  const faces = await fetch("/faces.json").then((res) => res.json());
  faceIndex = new Map();
  for (const face of faces.faces || []) {
    faceIndex.set(`${face.node}#${face.tri}`, face);
  }
  const gltf = await loadViewportModel();
  clearModel();
  modelRoot = gltf.scene;
  scene.add(modelRoot);
  applyMode(renderMode);
  setupAnimations(gltf.animations || []);
  if (fit) fitCamera(modelRoot);
  const fileName = fileNameFromPath(status.script_path) || status.name || "未命名模型";
  setModelTitle(fileName);
  currentSelector = "";
  selectorEl.textContent = "尚未选择";
  pickMetaEl.textContent = "";
  publishSelector("");
  const warnings = status.warnings || [];
  if (!warnings.length) {
    warningsEl.textContent = "没有未声明的漂浮壳体";
  } else {
    warningsEl.innerHTML = warnings
      .map((item) => `${item.message} @ (${Number(item.x).toFixed(2)}, ${Number(item.y).toFixed(2)}, ${Number(item.z).toFixed(2)})`)
      .join("<br>");
  }
  const warningText = warnings.length ? ` · 警告 ${warnings.length}` : "";
  const engineTris = Number(status.triangles) || 0;
  const glbTris = countExportedGlbTriangles(modelRoot);
  setStatus(
    `${fileName} · 引擎 ${Number(status.engine_ms).toFixed(2)} ms · 引擎三角面 ${engineTris} · 导出 GLB 三角面 ${glbTris} · 顶点 ${status.vertices}${warningText} · ${wasmNote}`,
    warnings.length > 0,
  );
}

async function showExternalGlb(name, buffer) {
  const loader = new GLTFLoader();
  const gltf = await loader.parseAsync(buffer, "");
  viewingExternalGlb = true;
  currentModelKey = `glb:${name}`;
  scriptEl.value = "";
  renderParams([]);
  faceIndex = new Map();
  clearModel();
  modelRoot = gltf.scene;
  scene.add(modelRoot);
  applyMode(renderMode);
  setupAnimations(gltf.animations || []);
  fitCamera(modelRoot);
  setModelTitle(name);
  currentSelector = "";
  selectorEl.textContent = "尚未选择";
  pickMetaEl.textContent = "";
  warningsEl.textContent = "外部 GLB 未做连通性检查";
  wasmNote = "已载入外部 GLB";
  const glbTris = countExportedGlbTriangles(modelRoot);
  setStatus(`${name} · 引擎三角面 — · 导出 GLB 三角面 ${glbTris} · ${wasmNote}`, false);
}

async function loadViewportModel() {
  const loader = new GLTFLoader();
  try {
    if (!wasmEngine) {
      wasmEngine = await loadSculta(fetch("/sculta.wasm"));
    }
    const prepared = await fetch("/prepared.sculta").then((res) => {
      if (!res.ok) throw new Error("无法读取待计算脚本");
      return res.text();
    });
    const session = wasmEngine.createSession();
    try {
      const observation = session.eval(prepared, { strict: true });
      if (observation && observation.ok === false) {
        throw new Error(observation.text || "WASM 计算失败");
      }
      const glb = session.exportSceneBytes("glb");
      const bytes = glb instanceof Uint8Array ? glb : new Uint8Array(glb);
      const copy = bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
      const gltf = await loader.parseAsync(copy, "");
      wasmNote = "浏览器 WASM 已计算";
      return gltf;
    } finally {
      session.free();
    }
  } catch (err) {
    wasmNote = `WASM 未能计算，改用本机导出的 GLB：${err}`;
    return loader.loadAsync(`/model.glb?ts=${Date.now()}`);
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
  const hits = raycaster.intersectObject(modelRoot, true).filter((hit) => hit.object.isMesh);
  if (!hits.length) return;
  const hit = hits[0];
  const node = meshNodeName(hit.object);
  const face = faceIndex.get(`${node}#${hit.faceIndex}`) || {
    node,
    part: node,
    tag: "side",
    group: "",
    selector: `${node}.side`,
  };
  currentSelector = face.selector;
  selectorEl.textContent = face.selector;
  pickMetaEl.textContent = face.group ? `零件 ${face.part} · 组 ${face.group} · ${face.tag}` : `零件 ${face.part} · ${face.tag}`;
  highlightFace(hit, face);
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
    caption.textContent = `${prefix}${ { front: "前视", right: "右视", top: "顶视", iso: "ISO" }[name] }`;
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
  roundNote.textContent = [round.prompt ? `提示词：${round.prompt}` : "", round.llm_note, round.review, round.error]
    .filter(Boolean)
    .join(" ");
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
  if (Number(roundSlider.value) > timelineRounds.length) roundSlider.value = String(Math.max(timelineRounds.length, 1));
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
    const note = [status.round?.llm_note, status.round?.review || status.error || "inspect 未通过"]
      .filter(Boolean)
      .join(" ");
    checkNoteEl.textContent = note;
    setStatus(status.error || "inspect 未通过", true);
    await refreshTimeline(true);
    return;
  }
  await showStatus(status, true);
  let saved = await saveCapturedViews(status.round.id);
  if (saved.recapture) {
    const refreshed = await fetch("/status.json").then((res) => res.json());
    if (refreshed.ok) await showStatus(refreshed, true);
    saved = await saveCapturedViews(status.round.id);
  }
  checkNoteEl.textContent = [status.round?.llm_note, saved.round?.review || status.round.review]
    .filter(Boolean)
    .join(" ");
  await refreshTimeline(true);
}

async function saveCapturedViews(id) {
  const views = await captureViews();
  return fetch("/timeline/views", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ id, views }),
  }).then((res) => res.json());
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
document.getElementById("load-camera").addEventListener("click", () => recompute({ model: "camera" }));
document.getElementById("load-bicycle").addEventListener("click", () => recompute({ model: "bicycle" }));
document.getElementById("load-assembly").addEventListener("click", () => recompute({ model: "assembly" }));
document.getElementById("load-floating").addEventListener("click", () => recompute({ model: "floating" }));
document.getElementById("load-lid").addEventListener("click", async () => {
  setStatus("正在载入铰链盒动画…", false);
  const response = await fetch("/samples/lid-open.glb");
  if (!response.ok) {
    setStatus("无法载入动画示例 GLB", true);
    return;
  }
  await showExternalGlb("lid-open.glb", await response.arrayBuffer());
});
glbFileEl.addEventListener("change", async () => {
  const file = glbFileEl.files && glbFileEl.files[0];
  if (!file) return;
  setStatus(`正在载入 ${file.name}…`, false);
  await showExternalGlb(file.name, await file.arrayBuffer());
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
  const duration = clipDuration();
  activeAction.paused = true;
  animPlaying = false;
  animPlayEl.textContent = "播放";
  activeAction.time = Number(animTimeEl.value) * duration;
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
window.addEventListener("keydown", (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
    event.preventDefault();
    recompute({ script: scriptEl.value });
  }
});
window.addEventListener("resize", resize);
resize();

let pageRevision = 0;
let viewerBusy = false;

fetch("/status.json")
  .then((res) => res.json())
  .then((status) => {
    if (!status.ok) {
      setStatus(status.error || "载入失败", true);
      return;
    }
    pageRevision = status.revision || 0;
    currentModelKey = modelKeyFromStatus(status);
    viewingExternalGlb = false;
    return showStatus(status, true).then(() => refreshTimeline(false));
  })
  .catch((err) => setStatus(String(err), true));

setInterval(async () => {
  if (viewerBusy) return;
  try {
    const status = await fetch("/status.json").then((res) => res.json());
    if (viewingExternalGlb) return;
    if (!status.ok || status.revision == null || status.revision === pageRevision) return;
    viewerBusy = true;
    pageRevision = status.revision;
    const nextKey = modelKeyFromStatus(status);
    const modelChanged = nextKey !== currentModelKey;
    viewingExternalGlb = false;
    await showStatus(status, modelChanged);
    currentModelKey = nextKey;
  } catch (err) {
    setStatus(String(err), true);
  } finally {
    viewerBusy = false;
  }
}, 1000);

renderer.setAnimationLoop(() => {
  const dt = clock.getDelta();
  if (mixer && animPlaying) mixer.update(dt);
  if (activeAction && animPlaying && !animScrubbing) syncAnimUi();
  controls.update();
  renderer.render(scene, camera);
});
