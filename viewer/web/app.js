import * as THREE from "three";
import { OrbitControls } from "/vendor/three/examples/jsm/controls/OrbitControls.js";
import { GLTFLoader } from "/vendor/three/examples/jsm/loaders/GLTFLoader.js";
import { RoomEnvironment } from "/vendor/three/examples/jsm/environments/RoomEnvironment.js";

const viewport = document.getElementById("viewport");
const statusEl = document.getElementById("status");

const scene = new THREE.Scene();
scene.background = new THREE.Color(0xd5dbe3);

const camera = new THREE.PerspectiveCamera(45, 1, 0.001, 100);
camera.position.set(0.28, 0.18, 0.36);

const renderer = new THREE.WebGLRenderer({ antialias: true });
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

function resize() {
  const width = viewport.clientWidth;
  const height = Math.max(viewport.clientHeight, 1);
  camera.aspect = width / height;
  camera.updateProjectionMatrix();
  renderer.setSize(width, height, false);
}

function fitCamera(object) {
  const box = new THREE.Box3().setFromObject(object);
  const size = box.getSize(new THREE.Vector3());
  const center = box.getCenter(new THREE.Vector3());
  const radius = Math.max(size.length() * 0.5, 0.02);
  const ground = scene.getObjectByName("ground");
  if (ground) {
    ground.position.y = box.min.y;
  }
  controls.target.copy(center);
  camera.near = Math.max(radius / 100, 0.0005);
  camera.far = radius * 40;
  camera.position.copy(center).add(new THREE.Vector3(radius * 1.6, radius * 1.05, radius * 2.1));
  camera.updateProjectionMatrix();
  controls.minDistance = radius * 0.35;
  controls.maxDistance = radius * 12;
  controls.update();
}

function setStatus(text, isError) {
  statusEl.textContent = text;
  statusEl.style.color = isError ? "#b42318" : "#334155";
}

async function loadModel() {
  const status = await fetch("/status.json").then((res) => res.json());
  if (!status.ok) {
    setStatus(status.error || "载入失败", true);
    return;
  }

  const loader = new GLTFLoader();
  const gltf = await loader.loadAsync("/model.glb");
  scene.add(gltf.scene);
  fitCamera(gltf.scene);
  setStatus(
    `${status.name} · 引擎 ${Number(status.engine_ms).toFixed(2)} ms · 三角面 ${status.triangles} · 顶点 ${status.vertices}`,
    false,
  );
}

window.addEventListener("resize", resize);
resize();
loadModel().catch((err) => {
  setStatus(String(err), true);
});

renderer.setAnimationLoop(() => {
  controls.update();
  renderer.render(scene, camera);
});
