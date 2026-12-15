import { CONFIG } from './config.js';
import { modelFilename } from './model-key.js';
const root = document.documentElement;
const canvas = document.getElementById('scene');
const gate = document.getElementById('client-gate');
const form = document.getElementById('client-form');
const input = document.getElementById('client-key');
const submit = document.getElementById('client-submit');
const status = document.getElementById('client-status');
const overlay = document.getElementById('overlay');
const overlayText = document.getElementById('overlay-text');
const sourceLabel = document.getElementById('source-label');
const btnRotate = document.getElementById('btn-rotate');
const btnReset = document.getElementById('btn-reset');
const flapsPanel = document.getElementById('flaps-panel');
const flapsList = document.getElementById('flaps-list');
const btnFlapsReset = document.getElementById('btn-flaps-reset');
const animPanel = document.getElementById('anim-panel');
const animSlider = document.getElementById('anim-slider');
const btnAnimPlay = document.getElementById('btn-anim-play');
const animPlayText = document.getElementById('anim-play-text');
const animIcon = document.getElementById('anim-icon');
const animValLabel = document.getElementById('anim-val-label');
const btnGizmo = document.getElementById('btn-gizmo');
const btnBonesReset = document.getElementById('btn-bones-reset');
const bonePanel = document.getElementById('bone-panel');
const boneNameEl = document.getElementById('bone-name');
const boneAngleEl = document.getElementById('bone-angle');
const boneSliderRow = document.getElementById('bone-slider-row');
const boneSlider = document.getElementById('bone-slider');
const btnGizmoHinge = document.getElementById('btn-gizmo-hinge');
const btnGizmoFree = document.getElementById('btn-gizmo-free');
const btnBoneClose = document.getElementById('btn-bone-close');
const btnBoneReset = document.getElementById('btn-bone-reset');
const visorLive = document.getElementById('visor-live');
const actionsToolbar = document.querySelector('.hud--actions[role="toolbar"]');
let viewer = null;
let busy = false;
let lastSelectedBoneName = null;

function announce(message) {
  if (visorLive) visorLive.textContent = message;
}

function refreshToolbarTabOrder() {
  if (!actionsToolbar || 'focusGroup' in HTMLElement.prototype) return;
  const visible = Array.from(actionsToolbar.querySelectorAll('button')).filter((b) => !b.hidden);
  if (!visible.length) return;
  const activeIdx = visible.indexOf(document.activeElement);
  const keepIdx = activeIdx >= 0 ? activeIdx : 0;
  visible.forEach((b, i) => (b.tabIndex = i === keepIdx ? 0 : -1));
}

function syncBoneGizmoUI(info = {}) {
  const hasSkeleton = Boolean(info.hasSkeleton);
  const enabled = Boolean(info.enabled);
  const selected = info.selected || null;
  const mode = info.mode || 'hinge';

  root.dataset.hasSkeleton = hasSkeleton ? 'true' : 'false';
  if (btnGizmo) {
    btnGizmo.hidden = !hasSkeleton;
    btnGizmo.setAttribute('aria-pressed', String(enabled));
  }
  if (btnBonesReset) {
    btnBonesReset.hidden = !hasSkeleton;
  }
  refreshToolbarTabOrder();

  if (!bonePanel) return;

  if (!hasSkeleton || !enabled || !selected) {
    bonePanel.hidden = true;
    lastSelectedBoneName = null;
    syncRotateButton();
    return;
  }

  bonePanel.hidden = false;
  if (boneNameEl) boneNameEl.textContent = selected.label;

  const isHinge = mode === 'hinge' && selected.hasHingeAxis;
  if (boneAngleEl) {
    if (isHinge) {
      const sign = selected.angleDeg > 0.05 ? '+' : '';
      boneAngleEl.textContent = `${sign}${selected.angleDeg.toFixed(1)}°`;
      boneAngleEl.hidden = false;
    } else {
      boneAngleEl.textContent = '3D';
      boneAngleEl.hidden = false;
    }
  }
  if (boneSliderRow) boneSliderRow.hidden = !isHinge;
  if (boneSlider && isHinge && document.activeElement !== boneSlider) {
    boneSlider.value = String(Math.round(selected.angleDeg * 2) / 2);
  }
  if (btnGizmoHinge) {
    btnGizmoHinge.hidden = !selected.hasHingeAxis;
    btnGizmoHinge.setAttribute('aria-pressed', String(isHinge));
  }
  if (btnGizmoFree) {
    btnGizmoFree.setAttribute('aria-pressed', String(!isHinge));
  }
  for (const presetBtn of bonePanel.querySelectorAll('[data-bone-angle]')) {
    presetBtn.hidden = !isHinge;
  }

  if (selected.name !== lastSelectedBoneName) {
    lastSelectedBoneName = selected.name;
    announce(`Zona seleccionada: ${selected.label}`);
  }
  syncRotateButton();
}

function returnToGate(message = '') {
  root.dataset.visorState = message ? 'error' : 'idle';
  root.dataset.visorReady = 'false';
  root.dataset.hasSkeleton = 'false';
  root.dataset.hasAnimations = 'false';
  overlay.classList.add('overlay--hidden');
  gate.hidden = false;
  if (animPanel) animPanel.hidden = true;
  if (bonePanel) bonePanel.hidden = true;
  if (btnGizmo) btnGizmo.hidden = true;
  if (btnBonesReset) btnBonesReset.hidden = true;
  status.textContent = message;
  input.disabled = submit.disabled = false;
  input.focus();
}
function syncRotateButton() {
  const active = viewer?.autoRotate;
  btnRotate.textContent = active ? 'Pausar giro' : 'Animar';
  btnRotate.setAttribute('aria-pressed', String(Boolean(active)));
}
async function getViewer() {
  if (viewer) return viewer;
  // No Three.js, WebGL context or model is loaded before a key is submitted.
  let timer;
  try {
    const module = await Promise.race([
      import('./viewer.js?v=20261215-gizmo'),
      new Promise((_, reject) => { timer = setTimeout(() => reject(new Error('Comprueba tu conexión e inténtalo de nuevo.')), 20000); })
    ]);
    viewer = new module.ModelViewer(canvas, CONFIG);
    viewer.onAnimationUpdate = (progress, isPlaying) => {
      const pct = Math.round(progress * 100);
      if (animSlider && document.activeElement !== animSlider) animSlider.value = pct;
      if (animValLabel) animValLabel.textContent = pct + '%';
      syncAnimButton(isPlaying);
    };
    viewer.onBoneGizmoUpdate = (info) => {
      syncBoneGizmoUI(info);
    };
  } finally { clearTimeout(timer); }
  viewer.onStatus = (state, detail = {}) => {
    if (state === 'loading') {
      root.dataset.visorState = 'loading';
      overlayText.textContent = 'Cargando tu caja…';
      overlay.classList.remove('overlay--hidden');
    } else if (state === 'ready') {
      root.dataset.visorState = 'ready';
      root.dataset.visorReady = 'true';
      root.dataset.hasAnimations = detail.hasAnimations ? 'true' : 'false';
      root.dataset.hasSkeleton = detail.hasSkeleton ? 'true' : 'false';
      sourceLabel.textContent = viewer.contentLabel;
      buildFlapsUI();
      syncRotateButton();
      gate.hidden = true;
      overlay.classList.add('overlay--hidden');
      if (animPanel) {
        animPanel.hidden = !detail.hasAnimations;
        animSlider.value = 0;
        animValLabel.textContent = '0%';
        syncAnimButton(false);
      }
      syncBoneGizmoUI({
        hasSkeleton: detail.hasSkeleton,
        enabled: viewer.boneGizmo?.enabled ?? true,
        mode: viewer.boneGizmo?.mode ?? 'hinge',
        selected: null,
      });
    } else if (state === 'error') {
      const missing = detail.error?.response?.status === 404;
      returnToGate(missing ? 'No encontramos una caja con esa clave. Comprueba el nombre y las mayúsculas. Si acaba de publicarse, espera unos minutos.' : 'No se ha podido cargar la caja. Comprueba la clave y tu conexión, e inténtalo de nuevo.');
    }
  };
  return viewer;
}

form.addEventListener('submit', async event => {
  event.preventDefault();
  if (busy) return;
  let filename;
  try { filename = modelFilename(input.value); }
  catch (error) { returnToGate(error.message); return; }
  busy = true;
  input.disabled = submit.disabled = true;
  status.textContent = 'Preparando tu caja…';
  try {
    const current = await getViewer();
    await current.loadModel('./modelos/' + encodeURIComponent(filename) + '?v=' + Date.now(), filename);
  } catch (error) {
    returnToGate('No se ha podido iniciar el visor. Comprueba tu conexión y que tu navegador admita WebGL.');
  } finally {
    busy = false;
    input.disabled = submit.disabled = false;
  }
});

function syncAnimButton(isPlaying) {
  if (!btnAnimPlay) return;
  if (isPlaying) {
    animIcon.textContent = '⏸';
    animPlayText.textContent = 'Detener';
  } else {
    animIcon.textContent = '▶';
    animPlayText.textContent = 'Montaje';
  }
}

animSlider?.addEventListener('input', () => {
  if (!viewer) return;
  const val = Number(animSlider.value);
  if (animValLabel) animValLabel.textContent = val + '%';
  viewer.setAnimationProgress(val / 100);
  syncAnimButton(false);
});

btnAnimPlay?.addEventListener('click', () => {
  if (!viewer) return;
  viewer.toggleAnimation();
});

document.getElementById('btn-change').addEventListener('click', () => {
  if (busy) return;
  viewer?.dispose();
  viewer = null;
  input.value = '';
  returnToGate();
});
btnRotate.addEventListener('click', () => { viewer?.toggleAutoRotate(); syncRotateButton(); });
btnReset.addEventListener('click', () => viewer?.resetView());
btnGizmo?.addEventListener('click', () => {
  if (!viewer) return;
  const next = !(viewer.boneGizmo?.enabled ?? true);
  viewer.setBoneGizmoEnabled(next);
  announce(next ? 'Rotación de zonas activada' : 'Rotación de zonas desactivada');
});
btnBonesReset?.addEventListener('click', () => {
  if (!viewer) return;
  viewer.resetAllBones();
  announce('Todos los huesos restablecidos a su posición inicial');
});
boneSlider?.addEventListener('input', () => {
  if (!viewer) return;
  viewer.setSelectedBoneAngle(Number(boneSlider.value));
});
btnGizmoHinge?.addEventListener('click', () => viewer?.setBoneGizmoMode('hinge'));
btnGizmoFree?.addEventListener('click', () => viewer?.setBoneGizmoMode('free3d'));
btnBoneClose?.addEventListener('click', () => viewer?.deselectBone());
btnBoneReset?.addEventListener('click', () => {
  viewer?.resetSelectedBone();
  announce('Zona restablecida a su ángulo inicial');
});
bonePanel?.addEventListener('click', (event) => {
  const target = event.target instanceof HTMLElement ? event.target.closest('[data-bone-angle]') : null;
  if (!target || !viewer) return;
  viewer.setSelectedBoneAngle(Number(target.dataset.boneAngle));
});

// Fallback de roving-tabindex para navegadores sin `focusgroup` nativo
if (actionsToolbar && !('focusGroup' in HTMLElement.prototype)) {
  const getVisibleItems = () =>
    Array.from(actionsToolbar.querySelectorAll('button')).filter((b) => !b.hidden);
  refreshToolbarTabOrder();
  actionsToolbar.addEventListener('focusin', ({ target }) => {
    const visible = getVisibleItems();
    if (visible.includes(target)) {
      visible.forEach((b) => (b.tabIndex = b === target ? 0 : -1));
    }
  });
  actionsToolbar.addEventListener('keydown', (event) => {
    const visible = getVisibleItems();
    const idx = visible.indexOf(document.activeElement);
    if (idx < 0 || !visible.length) return;
    const rtl = getComputedStyle(actionsToolbar).direction === 'rtl';
    let next = -1;
    if (event.key === 'ArrowRight') next = (idx + (rtl ? -1 : 1) + visible.length) % visible.length;
    else if (event.key === 'ArrowLeft') next = (idx + (rtl ? 1 : -1) + visible.length) % visible.length;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = visible.length - 1;
    if (next >= 0) {
      event.preventDefault();
      visible[next].focus();
    }
  });
}

window.addEventListener('keydown', event => {
  if (root.dataset.visorState !== 'ready' || event.target instanceof HTMLInputElement || event.target instanceof HTMLButtonElement) return;
  if (event.code === 'Space') { event.preventDefault(); viewer?.toggleAutoRotate(); syncRotateButton(); }
  if (event.key.toLowerCase() === 'r') viewer?.resetView();
  if (event.key === 'Escape') viewer?.deselectBone();
});
canvas.addEventListener('webglcontextlost', event => {
  event.preventDefault();
  viewer?.dispose(); viewer = null;
  returnToGate('Se ha perdido la conexión con la tarjeta gráfica. Vuelve a introducir la clave.');
});
// Prevent a dropped file from replacing the customer page.
for (const type of ['dragover', 'drop']) window.addEventListener(type, event => event.preventDefault());
try {
  const initial = new URLSearchParams(window.location.search).get('caja') || new URLSearchParams(window.location.search).get('clave') || new URLSearchParams(window.location.search).get('key');
  if (initial) input.value = initial;
} catch (_) {}

/** Controles de cada solapa (slider y número), por identificador. */
const flapControls = new Map();

/** Aplica una apertura y deja los dos controles de esa solapa a la par. */
function applyFlapAperture(id, value) {
  const applied = viewer.setFlapAperture(id, value);
  if (applied === undefined) return;

  const controls = flapControls.get(id);
  if (!controls) return;
  controls.range.value = String(applied);
  controls.number.value = String(applied);
}

/** Copia el estado actual del visor a los controles. */
function syncFlapsUI() {
  for (const flap of viewer.flaps ?? []) {
    const controls = flapControls.get(flap.id);
    if (!controls) continue;
    const value = String(Math.round(flap.aperture ?? 0));
    controls.range.value = value;
    controls.number.value = value;
  }
}

/** Crea (o rehace) los controles de las solapas del modelo cargado. */
function buildFlapsUI() {
  if (!flapsList || !flapsPanel) return;

  flapsList.textContent = '';
  flapControls.clear();

  const flaps = viewer.flaps ?? [];
  flapsPanel.hidden = flaps.length === 0;

  for (const flap of flaps) {
    const rangeId = `flap-${flap.id}`;

    const item = document.createElement('li');
    item.className = 'flap';

    const label = document.createElement('label');
    label.className = 'flap__name';
    label.htmlFor = rangeId;
    label.textContent = flap.label || flap.id;

    const range = document.createElement('input');
    range.type = 'range';
    range.className = 'flap__range';
    range.id = rangeId;
    range.min = '0';
    range.max = '100';
    range.step = '1';

    const value = document.createElement('span');
    value.className = 'flap__value';

    const number = document.createElement('input');
    number.type = 'number';
    number.className = 'flap__num';
    number.id = `${rangeId}-value`;
    number.min = '0';
    number.max = '100';
    number.step = '1';
    number.inputMode = 'numeric';
    number.setAttribute('aria-label', `${flap.label || flap.id}: apertura en porcentaje`);

    const unit = document.createElement('span');
    unit.className = 'flap__unit';
    unit.textContent = '%';
    unit.setAttribute('aria-hidden', 'true');

    value.append(number, unit);
    item.append(label, range, value);
    flapsList.append(item);

    flapControls.set(flap.id, { range, number });

    // El slider mueve la solapa mientras se arrastra.
    range.addEventListener('input', () => applyFlapAperture(flap.id, range.value));

    // El número se aplica al escribirlo; mientras el campo está vacío o a
    // medias no se toca nada, para no mover la solapa antes de tiempo.
    const applyFromNumber = () => {
      const raw = number.value.trim();
      if (raw === '' || Number.isNaN(Number(raw))) return;
      applyFlapAperture(flap.id, raw);
    };
    number.addEventListener('input', applyFromNumber);
    number.addEventListener('change', applyFromNumber);
  }

  syncFlapsUI();
}

btnFlapsReset?.addEventListener('click', () => {
  viewer.resetFlaps();
  syncFlapsUI();
});

