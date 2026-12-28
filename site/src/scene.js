import * as THREE from 'three';
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';

const SANS = '"Host Grotesk", sans-serif', MONO = '"Geist Mono", monospace';
const BLUE = '#2456e6', GREEN = '#17834f', INK = '#171a1f', GREY = '#59616d';
const UNIT = 250, SHARP = 2; // drawing pixels per unit of the scene, and texture pixels per drawing pixel

export const MODULES = [
  { id: 'page', label: 'Web', w: 3.6, h: 2.62 },
  { id: 'terminal', label: 'Terminal', w: 2.95, h: 2.24 },
  { id: 'android', label: 'Android', w: 1.34, h: 2.72 },
  { id: 'ios', label: 'iPhone', w: 1.34, h: 2.72 },
  { id: 'redis', label: 'Your plugin', w: 1.9, h: 1.72 },
];
/** In the catalog, but not on the dock of the home page. */
const ALONE = [{ id: 'database', w: 2.95, h: 2.24 }, { id: 'desktop', w: 3.3, h: 2.4 }];
const GAP = 0.36;
function lineUp(modules) {
  const w = modules.reduce((sum, m) => sum + m.w, 0) + GAP * (modules.length - 1);
  let x = -w / 2;
  for (const m of modules) { m.x = x + m.w / 2; x += m.w + GAP; }
  return { w: w + (modules.length > 1 ? 0.9 : 1.1), h: 0.74, d: 2.1 };
}

const rr = (c, x, y, w, h, r, fill) => { c.beginPath(); c.roundRect(x, y, w, h, r); c.fillStyle = fill; c.fill(); };
const text = (c, s, x, y, font, fill, align = 'left') => { c.font = font; c.fillStyle = fill; c.textAlign = align; c.fillText(s, x, y); };

function mug(c, x, y, s) {
  rr(c, x, y, s, s, s * 0.16, '#e9edf3');
  c.lineWidth = s * 0.075; c.strokeStyle = '#d2503a';
  c.beginPath(); c.arc(x + s * 0.68, y + s * 0.5, s * 0.13, -1.5, 1.5); c.stroke();
  rr(c, x + s * 0.24, y + s * 0.28, s * 0.44, s * 0.46, s * 0.07, '#d2503a');
  rr(c, x + s * 0.24, y + s * 0.28, s * 0.44, s * 0.07, s * 0.03, '#23262b');
}
function tick(c, x, y, r) {
  c.beginPath(); c.arc(x, y, r, 0, 7); c.fillStyle = GREEN; c.fill();
  c.strokeStyle = '#fff'; c.lineWidth = r * 0.24; c.lineCap = c.lineJoin = 'round';
  c.beginPath(); c.moveTo(x - r * 0.42, y + r * 0.04); c.lineTo(x - r * 0.1, y + r * 0.36); c.lineTo(x + r * 0.46, y - r * 0.32); c.stroke();
}
function button(c, x, y, w, h, step, radius) {
  if (step === 1) { c.lineWidth = 6; c.strokeStyle = '#ffc400'; c.beginPath(); c.roundRect(x - 7, y - 7, w + 14, h + 14, radius + 7); c.stroke(); }
  rr(c, x, y, w, h, radius, step === 1 ? '#173fb4' : BLUE);
  text(c, 'Place order', x + w / 2, y + h / 2 + 11, `600 31px ${SANS}`, '#fff', 'center');
}

const draw = {
  page(c, w, h, step) {
    rr(c, 0, 0, w, h, 0, '#fff');
    rr(c, 0, 0, w, 64, 0, '#e9ecf0');
    [0, 1, 2].forEach(i => { c.beginPath(); c.arc(32 + i * 25, 32, 8, 0, 7); c.fillStyle = '#c3c9d1'; c.fill(); });
    rr(c, 126, 12, w - 252, 40, 20, '#fff');
    text(c, 'localhost:3000/cart', w / 2, 41, `400 25px ${SANS}`, '#4e5661', 'center');
    if (step === 2) {
      tick(c, 88, 200, 42);
      text(c, 'Order placed', 158, 218, `700 58px ${SANS}`, INK);
      text(c, 'It arrives on Thursday.', 158, 268, `400 31px ${SANS}`, GREY);
      rr(c, 46, 330, w - 92, 200, 20, '#f2f4f7');
      mug(c, 74, 358, 144);
      text(c, 'Order 1042', 250, 418, `600 34px ${SANS}`, INK);
      text(c, '2 enamel mugs', 250, 464, `400 31px ${SANS}`, GREY);
      text(c, '$36.00', w - 78, 440, `600 34px ${SANS}`, INK, 'right');
      return;
    }
    text(c, 'Your cart', 46, 160, `700 56px ${SANS}`, INK);
    rr(c, 46, 200, w - 92, 200, 20, '#f2f4f7');
    mug(c, 74, 228, 144);
    text(c, 'Enamel mug', 250, 290, `600 34px ${SANS}`, INK);
    text(c, 'Quantity 2', 250, 336, `400 31px ${SANS}`, GREY);
    text(c, '$36.00', w - 78, 312, `600 34px ${SANS}`, INK, 'right');
    text(c, 'Total', 46, 508, `400 31px ${SANS}`, GREY);
    text(c, '$36.00', 46, 556, `700 44px ${SANS}`, INK);
    button(c, w - 46 - 340, 474, 340, 88, step, 16);
  },
  terminal(c, w, h, step) {
    rr(c, 0, 0, w, h, 0, '#15181d');
    const f = (n = 400) => `${n} 28px ${MONO}`, L = i => 62 + i * 46, l = 36, r = w - 36;
    text(c, '$', l, L(0), f(), '#8b94a0'); text(c, 'tinmug cart', l + 34, L(0), f(600), '#fff');
    text(c, '2 enamel mugs', l, L(1.5), f(), '#d5dae1'); text(c, '$36.00', r, L(1.5), f(), '#d5dae1', 'right');
    text(c, 'Delivery', l, L(2.5), f(), '#d5dae1'); text(c, 'free', r, L(2.5), f(), '#d5dae1', 'right');
    rr(c, l, L(3.05), r - l, 2, 0, '#444c57');
    text(c, 'Total', l, L(4), f(600), '#fff'); text(c, '$36.00', r, L(4), f(600), '#fff', 'right');
    if (step === 1) rr(c, l - 14, L(5.6) - 37, r - l + 28, 54, 8, '#ffc400');
    const on = step === 1 ? '#15181d' : '#8b94a0';
    text(c, 'Place order', l, L(5.6), f(step === 1 ? 600 : 400), on); text(c, 'Enter', r, L(5.6), f(), on, 'right');
    if (step === 2) { text(c, '✓ Order placed', l, L(7.2), f(600), '#59d694'); text(c, 'Order 1042, on Thursday', l, L(8.2), f(), '#d5dae1'); }
  },
  phone(c, w, h, step, ios) {
    rr(c, 0, 0, w, h, 0, ios ? '#eff1f5' : '#fff');
    text(c, '9:41', ios ? 54 : 26, 45, `600 21px ${SANS}`, INK, ios ? 'center' : 'left');
    rr(c, w - 56, 29, 30, 15, 5, INK);
    if (ios) rr(c, w / 2 - 44, 20, 88, 29, 15, '#0c0d10'); else { c.beginPath(); c.arc(w / 2, 36, 11, 0, 7); c.fillStyle = '#0c0d10'; c.fill(); }
    const P = 24, top = ios ? '#fff' : '#f2f4f7';
    if (step === 2) {
      tick(c, w / 2, 236, 44);
      text(c, 'Order placed', w / 2, 340, `700 38px ${SANS}`, INK, 'center');
      text(c, 'It arrives on', w / 2, 388, `400 27px ${SANS}`, GREY, 'center');
      text(c, 'Thursday.', w / 2, 422, `400 27px ${SANS}`, GREY, 'center');
    } else {
      text(c, 'Your cart', P, 120, `700 42px ${SANS}`, INK);
      rr(c, P - 6, 150, w - 2 * P + 12, 252, 20, top);
      mug(c, P + 12, 168, 112);
      text(c, 'Enamel mug', P + 12, 330, `600 29px ${SANS}`, INK);
      text(c, 'Quantity 2', P + 12, 370, `400 26px ${SANS}`, GREY);
      text(c, 'Total', P, 460, `400 27px ${SANS}`, GREY); text(c, '$36.00', w - P, 460, `600 29px ${SANS}`, INK, 'right');
      button(c, P, h - 140, w - 2 * P, 78, step, ios ? 20 : 39);
    }
    rr(c, w / 2 - 52, h - 22, 104, 6, 3, INK);
  },
  android(c, w, h, step) { draw.phone(c, w, h, step, false); },
  ios(c, w, h, step) { draw.phone(c, w, h, step, true); },
  database(c, w, h, step) {
    rr(c, 0, 0, w, h, 0, '#fff');
    text(c, 'orders', 36, 74, `600 38px ${MONO}`, INK); text(c, step === 2 ? '3 rows' : '2 rows', w - 36, 74, `400 27px ${MONO}`, GREY, 'right');
    rr(c, 0, 108, w, 62, 0, '#e9ecf0');
    const row = (y, cells, fill, bold) => { text(c, cells[0], 36, y, `${bold} 28px ${MONO}`, fill); text(c, cells[1], 190, y, `${bold} 28px ${MONO}`, fill); text(c, cells[2], w - 36, y, `${bold} 28px ${MONO}`, fill, 'right'); };
    row(149, ['id', 'customer', 'total'], GREY, 500);
    row(228, ['1040', 'Bob', '$12.00'], INK, 400); rr(c, 36, 254, w - 72, 2, 0, '#e1e5ea');
    row(306, ['1041', 'Cleo', '$18.00'], INK, 400);
    if (step === 2) { rr(c, 18, 340, w - 36, 72, 12, '#ffc400'); row(386, ['1042', 'Ada', '$36.00'], INK, 600); }
  },
  desktop(c, w, h, step) {
    rr(c, 0, 0, w, h, 0, '#dfe5ee');
    rr(c, 0, 0, w, 44, 0, '#f7f8fa');
    text(c, 'Shop', 28, 31, `700 24px ${SANS}`, INK); ['File', 'Edit', 'Window'].forEach((name, i) => text(c, name, 112 + [0, 66, 138][i], 31, `400 24px ${SANS}`, INK));
    rr(c, 74, 88, w - 148, h - 136, 18, '#fff');
    ['#ec6a5e', '#f4bf4f', '#61c554'].forEach((color, i) => { c.beginPath(); c.arc(106 + i * 28, 118, 9, 0, 7); c.fillStyle = color; c.fill(); });
    if (step === 2) { tick(c, w / 2, 230, 44); text(c, 'Order placed', w / 2, 336, `700 44px ${SANS}`, INK, 'center'); text(c, 'It arrives on Thursday.', w / 2, 384, `400 27px ${SANS}`, GREY, 'center'); return; }
    text(c, 'Your cart', 110, 206, `700 44px ${SANS}`, INK); text(c, '2 enamel mugs', 110, 272, `400 29px ${SANS}`, GREY); text(c, '$36.00', w - 110, 272, `600 29px ${SANS}`, INK, 'right');
    button(c, w - 110 - 260, h - 160, 260, 74, step, 14);
  },
  redis(c, w, h, step) {
    rr(c, 0, 0, w, h, 0, '#ffc400');
    text(c, 'redis', 30, 64, `600 40px ${MONO}`, INK);
    text(c, step === 2 ? '2 keys' : '1 key', w - 30, 64, `400 27px ${MONO}`, INK, 'right');
    rr(c, 30, 92, w - 60, 3, 0, INK);
    text(c, 'cart:42', 30, 154, `500 28px ${MONO}`, INK); text(c, '2 mugs', w - 30, 154, `400 28px ${MONO}`, INK, 'right');
    if (step === 2) { rr(c, 18, 184, w - 36, 60, 10, INK); text(c, 'order:1042', 30, 223, `500 28px ${MONO}`, '#ffc400'); text(c, 'placed', w - 30, 223, `400 28px ${MONO}`, '#ffc400', 'right'); }
  },
};

export async function mount(host, { onStep, onPick, onLayout, only }) {
  const modules = only ? [...MODULES, ...ALONE].filter(m => m.id === only) : MODULES, DOCK = lineUp(modules);
  await Promise.all(['400 30px "Host Grotesk"', '600 30px "Host Grotesk"', '700 30px "Host Grotesk"', '400 30px "Geist Mono"', '500 30px "Geist Mono"', '600 30px "Geist Mono"'].map(f => document.fonts.load(f)));
  const still = only || matchMedia('(prefers-reduced-motion: reduce)').matches;
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, preserveDrawingBuffer: !!only });
  renderer.setPixelRatio(Math.min(Math.max(devicePixelRatio, 1.6), 2));
  renderer.toneMapping = THREE.NeutralToneMapping;
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFSoftShadowMap;
  host.append(renderer.domElement);

  const scene = new THREE.Scene();
  scene.environment = new THREE.PMREMGenerator(renderer).fromScene(new RoomEnvironment(), 0.05).texture;
  const camera = new THREE.PerspectiveCamera(20, 1, 1, 100);
  const key = new THREE.DirectionalLight('#fff6e6', 2.1);
  key.position.set(-7, 9, 3.2); key.castShadow = true;
  key.shadow.mapSize.set(2048, 2048); key.shadow.radius = 9; key.shadow.bias = -0.0006; key.shadow.normalBias = 0.03;
  Object.assign(key.shadow.camera, { left: -9, right: 9, top: 6, bottom: -4, far: 40 });
  scene.add(key);

  const rim = new THREE.DirectionalLight('#ffffff', 0.8); rim.position.set(5, 4, 9); scene.add(rim);

  const plastic = (color, roughness = 0.5) => new THREE.MeshPhysicalMaterial({ color, roughness, metalness: 0, clearcoat: 0.25, clearcoatRoughness: 0.45 });
  const box = (w, h, d, r, material) => { const m = new THREE.Mesh(new RoundedBoxGeometry(w, h, d, 6, r), material); m.castShadow = m.receiveShadow = true; return m; };

  const floor = new THREE.Mesh(new THREE.PlaneGeometry(60, 30), new THREE.ShadowMaterial({ opacity: 0.2 }));
  floor.rotation.x = -Math.PI / 2; floor.position.y = -DOCK.h; floor.receiveShadow = true; scene.add(floor);

  const shell = plastic('#2a2d33', 0.55);
  const dock = box(DOCK.w, DOCK.h, DOCK.d, 0.17, shell); dock.position.y = -DOCK.h / 2; scene.add(dock);
  const cable = new THREE.Mesh(new THREE.TubeGeometry(new THREE.CatmullRomCurve3([[-DOCK.w / 2 + 0.05, -0.38, -0.3], [-DOCK.w / 2 - 0.7, -0.42, -0.3], [-DOCK.w / 2 - 1.7, -0.62, 0.25], [-DOCK.w / 2 - 3.4, -0.64, 0], [-DOCK.w / 2 - 7, -0.64, -1.8]].map(p => new THREE.Vector3(...p))), 90, 0.085, 16), plastic('#ffc400', 0.42));
  cable.castShadow = true; if (!only) scene.add(cable);
  const collar = box(0.3, 0.32, 0.32, 0.07, plastic('#17191d')); collar.position.set(-DOCK.w / 2 - 0.1, -0.38, -0.3); if (!only) scene.add(collar);

  const bodies = { page: '#f1f2f4', terminal: '#3a3e46', android: '#54705f', ios: '#cfd3da', redis: '#ffc400', database: '#f1f2f4', desktop: '#cfd3da' };
  for (const m of modules) {
    const D = m.id === 'page' || m.id === 'terminal' ? 0.24 : 0.2, edge = m.id === 'redis' ? 0.05 : 0.07;
    const radius = m.id === 'android' || m.id === 'ios' ? 0.19 : 0.1;
    m.group = new THREE.Group(); m.group.position.set(m.x, 0, -0.1); scene.add(m.group);
    m.tilt = new THREE.Group(); m.tilt.rotation.x = -0.1; m.group.add(m.tilt);
    const body = box(m.w, m.h, D, Math.min(D / 2 - 0.002, 0.1), plastic(bodies[m.id], 0.42));
    if (radius > 0.12) {
      const s = new THREE.Shape(), a = m.w / 2 - 0.03, b = m.h / 2 - 0.03, r = radius;
      s.moveTo(-a + r, -b).lineTo(a - r, -b).absarc(a - r, -b + r, r, -Math.PI / 2, 0).lineTo(a, b - r).absarc(a - r, b - r, r, 0, Math.PI / 2).lineTo(-a + r, b).absarc(-a + r, b - r, r, Math.PI / 2, Math.PI).lineTo(-a, -b + r).absarc(-a + r, -b + r, r, Math.PI, Math.PI * 1.5);
      body.geometry = new THREE.ExtrudeGeometry(s, { depth: D - 0.06, bevelSize: 0.03, bevelThickness: 0.03, bevelSegments: 5, curveSegments: 14 }).translate(0, 0, -(D - 0.06) / 2);
    }
    body.position.y = m.h / 2 + 0.07; m.tilt.add(body);
    const W = m.w - edge * 2, H = m.h - edge * 2;
    m.canvas = Object.assign(document.createElement('canvas'), { width: Math.round(W * UNIT * SHARP), height: Math.round(H * UNIT * SHARP) });
    m.texture = new THREE.CanvasTexture(m.canvas); m.texture.colorSpace = THREE.SRGBColorSpace; m.texture.anisotropy = renderer.capabilities.getMaxAnisotropy();
    const glass = new THREE.Mesh(new THREE.PlaneGeometry(W, H), new THREE.MeshBasicMaterial({ map: m.texture, transparent: true, toneMapped: false }));
    glass.position.set(0, m.h / 2 + 0.07, D / 2 + 0.003); m.tilt.add(glass);
    m.corner = (radius > 0.12 ? radius - 0.03 : 0.06) * UNIT;
    const foot = box(Math.min(m.w * 0.62, 1.3), 0.34, 0.13, 0.03, plastic('#17191d')); foot.position.y = -0.07; m.tilt.add(foot);
    const pins = box(Math.min(m.w * 0.5, 1.1), 0.1, 0.135, 0.02, new THREE.MeshStandardMaterial({ color: '#d9a520', metalness: 1, roughness: 0.3 })); pins.position.y = -0.2; m.tilt.add(pins);
    const slot = box(Math.min(m.w * 0.72, 1.56), 0.05, 0.36, 0.024, plastic('#0d0e10', 0.9)); slot.position.set(m.x, -0.008, -0.1); slot.castShadow = false; scene.add(slot);
    m.led = new THREE.Mesh(new THREE.CapsuleGeometry(0.026, 0.2, 6, 12), new THREE.MeshBasicMaterial({ color: '#555b65', toneMapped: false }));
    m.led.rotation.z = Math.PI / 2; m.led.position.set(m.x, -0.012, 0.72); scene.add(m.led);
    body.userData.id = glass.userData.id = m.id;
    m.y = m.id === 'redis' ? 0.7 : 0; m.from = still ? m.y : m.y + 5; m.group.position.y = m.from; m.step = 0;
    m.paint = step => {
      m.step = step;
      const c = m.canvas.getContext('2d'); c.save(); c.clearRect(0, 0, m.canvas.width, m.canvas.height); c.scale(SHARP, SHARP);
      const w = m.canvas.width / SHARP, h = m.canvas.height / SHARP;
      c.beginPath(); c.roundRect(0, 0, w, h, m.corner); c.clip();
      draw[m.id](c, w, h, step); c.restore(); m.texture.needsUpdate = true;
      m.led.material.color.set(step === 2 ? '#3fd883' : step === 1 ? '#ffc400' : m.group.position.y > 0.1 ? '#555b65' : '#aeb4bd');
      onStep(m.id, step);
    };
    m.paint(0);
  }

  let current = modules[0], focus = 0, shown = 0, size = { w: 1, h: 1 }, seen = true;
  const mouse = { x: 0, y: 0 }, ease = { x: 0, y: 0 };
  const isNarrow = () => innerWidth <= 860, isPhone = () => innerWidth < 480; // a phone shows one device at a time
  function place() {
    if (only) { const near = modules[0].w > 2 ? 0.8 : 0.74; camera.position.set(-5.2 * near, 1 + 3.4 * near, 14.5 * near); camera.lookAt(0.1, 0.95, 0); camera.updateMatrixWorld(); return; }
    const aim = isPhone() ? shown : 0, span = isPhone() ? Math.max(4.5, 4.4 * camera.aspect) : DOCK.w + 1.1;
    const dist = Math.max(span / (2 * Math.tan(Math.PI / 18) * camera.aspect), isPhone() ? 0 : 12);
    camera.position.set(aim + ease.x * 1.1, dist * 0.2 + 0.6 - ease.y * 0.5, dist);
    camera.lookAt(aim, isPhone() ? 0.92 : 0.98, 0); camera.updateMatrixWorld();
  }
  function layout() {
    const r = host.getBoundingClientRect(); size = { w: r.width, h: r.height };
    renderer.setSize(r.width, r.height); camera.aspect = r.width / r.height; camera.updateProjectionMatrix(); place(); labels();
  }
  const v = new THREE.Vector3();
  function labels() { onLayout(modules.map(m => { v.set(m.x, -DOCK.h * 0.52, DOCK.d / 2).project(camera); return { id: m.id, x: (v.x + 1) / 2 * size.w, y: (1 - v.y) / 2 * size.h }; }), isNarrow()); }

  const jobs = new Map();
  const wait = ms => new Promise(done => setTimeout(done, ms));
  async function play(id, delay = 0) {
    const m = modules.find(m => m.id === id), job = {}; jobs.set(id, job);
    if (still) { m.y = 0; m.group.position.y = 0; m.paint(2); draw1(); return; }
    m.y = 0;
    await wait(delay); if (jobs.get(id) !== job) return; m.paint(0);
    await wait(650); if (jobs.get(id) !== job) return; m.paint(1);
    await wait(750); if (jobs.get(id) !== job) return; m.paint(2);
  }
  function select(id) { current = modules.find(m => m.id === id); focus = Math.max(-DOCK.w / 2 + 2, Math.min(DOCK.w / 2 - 2, current.x)); if (still) { shown = focus; place(); draw1(); } }

  const ray = new THREE.Raycaster(), hit = e => { const r = host.getBoundingClientRect(); ray.setFromCamera(new THREE.Vector2((e.clientX - r.left) / r.width * 2 - 1, 1 - (e.clientY - r.top) / r.height * 2), camera); return ray.intersectObjects(scene.children, true).find(i => i.object.userData.id)?.object.userData.id; };
  host.addEventListener('pointermove', e => { const r = host.getBoundingClientRect(); if (e.pointerType === 'mouse') { mouse.x = (e.clientX - r.left) / r.width - 0.5; mouse.y = (e.clientY - r.top) / r.height - 0.5; host.style.cursor = hit(e) ? 'pointer' : ''; } });
  host.addEventListener('pointerleave', () => { mouse.x = mouse.y = 0; });
  renderer.domElement.addEventListener('click', e => { const id = hit(e); if (id) onPick(id); });

  function theme(dark) { shell.color.set(dark ? '#3b4048' : '#2a2d33'); floor.material.opacity = dark ? 0.5 : 0.2; scene.environmentIntensity = dark ? 0.42 : 0.62; key.intensity = dark ? 1.7 : 2.1; draw1(); }
  function draw1() { renderer.render(scene, camera); }
  const began = performance.now(); let last = began;
  function frame(now) {
    if (!seen) return;
    const dt = Math.min((now - last) / 1000, 0.05), k = 1 - Math.exp(-dt * 7); last = now;
    ease.x += (mouse.x - ease.x) * k * 0.6; ease.y += (mouse.y - ease.y) * k * 0.6; shown += (focus - shown) * k;
    modules.forEach((m, i) => {
      const t = (now - began) / 1000 - 0.15 - i * 0.13;
      if (t < 0) return;
      const target = m.y + (m.y ? Math.sin(now / 900) * 0.035 : 0);
      m.group.position.y += (target - m.group.position.y) * (1 - Math.exp(-dt * 9));
    });
    place(); labels(); draw1(); requestAnimationFrame(frame);
  }
  new ResizeObserver(() => { layout(); draw1(); }).observe(host);
  new IntersectionObserver(([e]) => { const was = seen; seen = e.isIntersecting; if (seen && !was && !still) { last = performance.now(); requestAnimationFrame(frame); } }).observe(host);
  select(modules[0].id); shown = focus; layout();
  if (!still) requestAnimationFrame(frame);
  return { play, select, theme };
}
