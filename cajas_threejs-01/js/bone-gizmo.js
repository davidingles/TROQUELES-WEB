import * as THREE from 'three';
import { TransformControls } from 'three/addons/controls/TransformControls.js';

const ROOT_NAME_RE = /^(Root_Apoyo|Bone_Raiz|Base_Troquel|Armature|Scene|Escena)/i;
const SNAP_TARGETS = [-180, -135, -90, -45, 0, 45, 90, 135, 180];
const RING_SEGMENTS = 96;
const SECTOR_SEGMENTS = 36;

/**
 * Formatea el nombre técnico de un hueso/pivote en una etiqueta legible.
 * @param {THREE.Object3D} node
 * @returns {string}
 */
export function formatBoneLabel(node) {
  const raw = node?.name || 'Hueso';
  if (/^Panel_(\d+)$/i.test(raw)) {
    return raw.replace(/^Panel_(\d+)$/i, 'Panel $1');
  }
  if (/^Pivot_hinge_(.+)$/i.test(raw)) {
    return raw.replace(/^Pivot_hinge_/i, 'Bisagra ').replace(/_/g, '–');
  }
  return raw.replace(/_/g, ' ').replace(/\s+/g, ' ').trim();
}

function wrapPi(rad) {
  let a = rad;
  while (a > Math.PI) a -= Math.PI * 2;
  while (a < -Math.PI) a += Math.PI * 2;
  return a;
}

function signedAngleAroundAxis(qDelta, axisUnit) {
  const q = qDelta.clone().normalize();
  const sinHalf = q.x * axisUnit.x + q.y * axisUnit.y + q.z * axisUnit.z;
  const cosHalf = q.w;
  return 2 * Math.atan2(sinHalf, cosHalf);
}

function snapAngleDeg(deg, { shiftKey = false, ctrlKey = false } = {}) {
  const clamped = THREE.MathUtils.clamp(deg, -180, 180);
  if (shiftKey) return Math.round(clamped * 10) / 10;
  if (ctrlKey) return Math.round(clamped / 5) * 5;
  for (const target of SNAP_TARGETS) {
    if (Math.abs(clamped - target) <= 2.0) return target;
  }
  return Math.round(clamped * 10) / 10;
}

function distPointToSegment2D(px, py, ax, ay, bx, by) {
  const abx = bx - ax;
  const aby = by - ay;
  const lenSq = abx * abx + aby * aby;
  if (lenSq < 1e-8) return Math.hypot(px - ax, py - ay);
  const t = THREE.MathUtils.clamp(((px - ax) * abx + (py - ay) * aby) / lenSq, 0, 1);
  return Math.hypot(px - (ax + abx * t), py - (ay + aby * t));
}

function findAnimationRotationTrack(animations, node) {
  if (!animations?.length || !node) return null;
  const targets = new Set([`${node.name}.quaternion`, `${node.uuid}.quaternion`]);
  // Preferimos el clip de plegado principal (01_Plegado...) si existe.
  const ordered = [...animations].sort((a, b) => {
    const aPref = a.name?.includes('Plegado') && !a.name?.includes('Ciclo') ? 0 : 1;
    const bPref = b.name?.includes('Plegado') && !b.name?.includes('Ciclo') ? 0 : 1;
    return aPref - bPref;
  });

  for (const clip of ordered) {
    for (const track of clip.tracks || []) {
      if (targets.has(track.name) || track.name.endsWith(`.${node.name}.quaternion`)) {
        if (track.values && track.values.length >= 8) {
          return track;
        }
      }
    }
  }
  return null;
}

function inferAxisFromTrack(track) {
  if (!track || track.values.length < 8) return null;
  const vals = track.values;
  const count = Math.floor(vals.length / 4);
  const q0 = new THREE.Quaternion(vals[0], vals[1], vals[2], vals[3]).normalize();
  const q0Inv = q0.clone().invert();
  const qCur = new THREE.Quaternion();
  const dq = new THREE.Quaternion();

  let bestSinSq = 0;
  let bestDq = null;

  for (let i = 1; i < count; i++) {
    qCur.set(vals[i * 4], vals[i * 4 + 1], vals[i * 4 + 2], vals[i * 4 + 3]).normalize();
    dq.copy(q0Inv).multiply(qCur);
    if (dq.w < 0) dq.set(-dq.x, -dq.y, -dq.z, -dq.w);
    const sinSq = dq.x * dq.x + dq.y * dq.y + dq.z * dq.z;
    if (sinSq > bestSinSq) {
      bestSinSq = sinSq;
      bestDq = dq.clone();
    }
  }

  if (!bestDq || bestSinSq < 1e-5) return null;
  const axis = new THREE.Vector3(bestDq.x, bestDq.y, bestDq.z).normalize();
  return { axisLocal: axis, zeroQuat: q0 };
}

function axisVecFromName(name) {
  if (name === 'x') return new THREE.Vector3(1, 0, 0);
  if (name === 'z') return new THREE.Vector3(0, 0, 1);
  return new THREE.Vector3(0, 1, 0);
}

/**
 * Controlador de selección de áreas y gizmo 3D interactivo para rotar huesos
 * de un esqueleto .glb (tanto en modo bisagra 1 eje estilo Blender como en
 * rotación libre 3D con TransformControls).
 */
export class BoneGizmoController {
  /**
   * @param {object} options
   * @param {THREE.Scene} options.scene
   * @param {THREE.Camera} options.camera
   * @param {HTMLCanvasElement} options.canvas
   * @param {import('three/addons/controls/OrbitControls.js').OrbitControls} options.orbitControls
   * @param {object} [options.config]
   */
  constructor({ scene, camera, canvas, orbitControls, config = {} }) {
    this.scene = scene;
    this.camera = camera;
    this.canvas = canvas;
    this.orbitControls = orbitControls;
    this.config = config;

    /** Callback cuando cambia la selección o el ángulo del hueso. */
    this.onChange = () => {};
    /** Callback justo antes de modificar manualmente un hueso (pausa animación/giro). */
    this.onManualEdit = () => {};

    this.enabled = true;
    this.mode = 'hinge'; // 'hinge' | 'free3d'
    this.entries = [];
    this.entryByNode = new Map();
    this.skinnedMeshes = [];
    this.pickMeshes = [];
    this.selected = null;
    this.hovered = null;

    this._raycaster = new THREE.Raycaster();
    this._pointerNdc = new THREE.Vector2();
    this._drag = null;
    this._pointerDown = null;
    this._overGizmo = false;
    this._lastHoverCheck = 0;

    // Highlight overlays
    this._selectedOverlay = null;
    this._hoverOverlay = null;

    // Reusable math temporaries
    this._tmpV1 = new THREE.Vector3();
    this._tmpV2 = new THREE.Vector3();
    this._tmpV3 = new THREE.Vector3();
    this._tmpQ1 = new THREE.Quaternion();
    this._tmpM4 = new THREE.Matrix4();

    // Custom 3D Blender-style hinge gizmo
    this._hingeGroup = new THREE.Group();
    this._hingeGroup.name = 'BoneHingeGizmo';
    this._hingeGroup.visible = false;
    this._hingeGroup.renderOrder = 999;
    this.scene.add(this._hingeGroup);
    this._buildHingeGizmoVisuals();

    // Optional 3-axis TransformControls for free rotation or rigs without a single hinge axis
    this._transformControls = new TransformControls(this.camera, this.canvas);
    this._transformControls.setMode('rotate');
    this._transformControls.setSpace('local');
    this._transformControls.setSize(0.82);
    this._transformControls.enabled = false;
    this._transformControlsHelper =
      typeof this._transformControls.getHelper === 'function'
        ? this._transformControls.getHelper()
        : this._transformControls;
    this._transformControlsHelper.visible = false;
    this.scene.add(this._transformControlsHelper);

    this._transformControls.addEventListener('dragging-changed', (event) => {
      const dragging = Boolean(event.value);
      this.orbitControls.enabled = !dragging;
      if (dragging) {
        this._pointerDown = null;
        this.onManualEdit();
      }
    });
    this._transformControls.addEventListener('objectChange', () => {
      if (!this.selected || this.mode !== 'free3d') return;
      this._syncSelectedAngleFromBone();
      this._markSkinnedBoundsDirty();
      this._emitChange();
    });

    // Screen-space angle badge
    this._badge = document.createElement('div');
    this._badge.className = 'gizmo-badge';
    this._badge.setAttribute('aria-hidden', 'true');
    this._badge.hidden = true;
    (this.canvas.parentElement || document.body).appendChild(this._badge);

    // Bind pointer events in capture phase so the hinge gizmo takes priority over OrbitControls
    this._onPointerDown = this._onPointerDown.bind(this);
    this._onPointerMove = this._onPointerMove.bind(this);
    this._onPointerUp = this._onPointerUp.bind(this);
    this._onPointerLeave = this._onPointerLeave.bind(this);

    this.canvas.addEventListener('pointerdown', this._onPointerDown, { capture: true });
    window.addEventListener('pointermove', this._onPointerMove);
    window.addEventListener('pointerup', this._onPointerUp);
    window.addEventListener('pointercancel', this._onPointerUp);
    this.canvas.addEventListener('pointerleave', this._onPointerLeave);
  }

  /* ---------------------------------------------------------------- API --- */

  get hasSkeleton() {
    return this.entries.length > 0;
  }

  /**
   * Analiza un modelo recién cargado y registra los huesos/pivotes rotables.
   * @param {THREE.Object3D|null} root
   * @param {THREE.AnimationClip[]} [animations]
   * @param {Map<string, THREE.Quaternion>} [boneRestMap]
   */
  attachModel(root, animations = [], boneRestMap = new Map()) {
    this.clearModel();
    if (!root) return;

    root.updateMatrixWorld(true);

    const skinned = [];
    const regularMeshes = [];
    root.traverse((node) => {
      if (node.isSkinnedMesh && node.skeleton?.bones?.length) {
        skinned.push(node);
      } else if (node.isMesh) {
        regularMeshes.push(node);
      }
    });

    this.skinnedMeshes = skinned;

    if (skinned.length > 0) {
      this._indexSkinnedModel(skinned, animations, boneRestMap);
      this.pickMeshes = skinned;
    } else if (regularMeshes.length > 0) {
      this._indexHierarchicalModel(root, regularMeshes, animations);
      this.pickMeshes = regularMeshes;
    }

    this._emitChange();
  }

  clearModel() {
    this._endHingeDrag();
    this._clearOverlay('_selectedOverlay');
    this._clearOverlay('_hoverOverlay');
    this._detachTransformControls();
    this.selected = null;
    this.hovered = null;
    this.entries = [];
    this.entryByNode.clear();
    this.skinnedMeshes = [];
    this.pickMeshes = [];
    this._hingeGroup.visible = false;
    this._badge.hidden = true;
    this._updateCursor();
  }

  setEnabled(value) {
    this.enabled = Boolean(value);
    if (!this.enabled) {
      this.selectEntry(null);
      this._setHovered(null);
    }
    this._updateCursor();
    this._emitChange();
    return this.enabled;
  }

  setMode(mode) {
    if (mode !== 'hinge' && mode !== 'free3d') return;
    if (mode === 'hinge' && this.selected && !this.selected.hasHingeAxis) {
      this.mode = 'free3d';
    } else {
      this.mode = mode;
    }
    this._syncGizmoAttachment();
    this._emitChange();
  }

  /**
   * Selecciona un hueso/área por su descriptor (o null para deseleccionar).
   * @param {object|null} entry
   */
  selectEntry(entry) {
    if (this.selected === entry) return;
    this._endHingeDrag();
    this.selected = entry || null;
    this._clearOverlay('_selectedOverlay');

    if (this.selected) {
      this._syncSelectedAngleFromBone();
      this._selectedOverlay = this._createOverlayForEntry(this.selected, 0x38bdf8, 0.25);
      if (!this.selected.hasHingeAxis) {
        this.mode = 'free3d';
      }
    }

    this._syncGizmoAttachment();
    this._updateCursor();
    this._emitChange();
  }

  deselect() {
    this.selectEntry(null);
  }

  /**
   * Establece el ángulo del hueso seleccionado en grados (modo bisagra).
   * @param {number} degrees
   */
  setSelectedAngleDeg(degrees) {
    if (!this.selected || !this.selected.hasHingeAxis) return;
    this.onManualEdit();
    const clamped = THREE.MathUtils.clamp(Number(degrees) || 0, -180, 180);
    this._applyHingeAngle(this.selected, clamped);
    this._emitChange();
  }

  /** Restablece el hueso seleccionado a su orientación inicial al cargar. */
  resetSelectedBone() {
    if (!this.selected) return;
    this.onManualEdit();
    this.selected.node.quaternion.copy(this.selected.initialQuat);
    this._syncSelectedAngleFromBone();
    this._markSkinnedBoundsDirty();
    this._emitChange();
  }

  /** Restablece todos los huesos del modelo a su pose inicial. */
  resetAllBones() {
    if (!this.entries.length) return;
    this.onManualEdit();
    for (const entry of this.entries) {
      entry.node.quaternion.copy(entry.initialQuat);
      if (entry.hasHingeAxis) {
        entry.currentAngleDeg = entry.initialAngleDeg;
      }
    }
    this._markSkinnedBoundsDirty();
    this._emitChange();
  }

  /** Debe llamarse en cada frame del bucle de render para actualizar el gizmo. */
  update() {
    if (!this.selected || !this.enabled) {
      this._hingeGroup.visible = false;
      this._badge.hidden = true;
      return;
    }

    // Sincronizar por si la animación de montaje está moviendo el esqueleto
    this._syncSelectedAngleFromBone();

    if (this.mode === 'hinge' && this.selected.hasHingeAxis) {
      this._hingeGroup.visible = true;
      this._updateHingeGizmoVisuals();
    } else {
      this._hingeGroup.visible = false;
      this._badge.hidden = true;
    }
  }

  dispose() {
    this.clearModel();
    this.canvas.removeEventListener('pointerdown', this._onPointerDown, { capture: true });
    window.removeEventListener('pointermove', this._onPointerMove);
    window.removeEventListener('pointerup', this._onPointerUp);
    window.removeEventListener('pointercancel', this._onPointerUp);
    this.canvas.removeEventListener('pointerleave', this._onPointerLeave);

    this._transformControls.dispose();
    this.scene.remove(this._transformControlsHelper);
    this._disposeGroup(this._hingeGroup);
    this.scene.remove(this._hingeGroup);
    this._badge.remove();
  }

  /* --------------------------------------------------- indexación GLB --- */

  _indexSkinnedModel(skinnedMeshes, animations, boneRestMap) {
    const configPose = this.config.pose ?? {};
    const configFlaps = this.config.flaps ?? null;
    const flapAxisByName = new Map();
    if (configFlaps?.bones) {
      for (const item of configFlaps.bones) {
        flapAxisByName.set(item.bone, configFlaps.axis || 'y');
      }
    }

    for (const mesh of skinnedMeshes) {
      const skeleton = mesh.skeleton;
      const bones = skeleton.bones;
      const geo = mesh.geometry;
      const posAttr = geo.attributes.position;
      const idxAttr = geo.attributes.skinIndex;
      const wgtAttr = geo.attributes.skinWeight;
      if (!posAttr || !idxAttr || !wgtAttr) continue;

      const boneToIndex = new Map();
      bones.forEach((b, i) => boneToIndex.set(b, i));

      // Depth in skeleton tree (used to break ties toward child panel near welded hinges)
      const boneDepth = bones.map((b) => {
        let d = 0;
        let p = b.parent;
        while (p && p.isBone) {
          d++;
          p = p.parent;
        }
        return d;
      });

      const parentJointIndex = bones.map((b) =>
        b.parent && boneToIndex.has(b.parent) ? boneToIndex.get(b.parent) : -1,
      );

      // Build triangle ownership & vertex lists per joint
      const trianglesByJoint = bones.map(() => []);
      const ownedVertsByJoint = bones.map(() => new Set());
      const creaseVertsByJoint = bones.map(() => new Set());

      const vertCount = posAttr.count;
      for (let v = 0; v < vertCount; v++) {
        const j0 = idxAttr.getX(v);
        const j1 = idxAttr.getY(v);
        const j2 = idxAttr.getZ(v);
        const j3 = idxAttr.getW(v);
        const w0 = wgtAttr.getX(v);
        const w1 = wgtAttr.getY(v);
        const w2 = wgtAttr.getZ(v);
        const w3 = wgtAttr.getW(v);
        const pairs = [
          [j0, w0],
          [j1, w1],
          [j2, w2],
          [j3, w3],
        ];
        for (const [j, w] of pairs) {
          if (w >= 0.45 && j >= 0 && j < bones.length) {
            ownedVertsByJoint[j].add(v);
          }
        }
        for (const [j, w] of pairs) {
          if (w >= 0.08 && j >= 0 && j < bones.length) {
            const pj = parentJointIndex[j];
            if (pj >= 0) {
              const hasParent = pairs.some(([oj, ow]) => oj === pj && ow >= 0.08);
              if (hasParent) creaseVertsByJoint[j].add(v);
            }
          }
        }
      }

      const index = geo.index;
      const triCount = index ? Math.floor(index.count / 3) : Math.floor(posAttr.count / 3);
      const triJointWeights = new Map();

      for (let t = 0; t < triCount; t++) {
        const a = index ? index.getX(t * 3) : t * 3;
        const b = index ? index.getX(t * 3 + 1) : t * 3 + 1;
        const c = index ? index.getX(t * 3 + 2) : t * 3 + 2;

        triJointWeights.clear();
        for (const v of [a, b, c]) {
          const js = [idxAttr.getX(v), idxAttr.getY(v), idxAttr.getZ(v), idxAttr.getW(v)];
          const ws = [wgtAttr.getX(v), wgtAttr.getY(v), wgtAttr.getZ(v), wgtAttr.getW(v)];
          for (let k = 0; k < 4; k++) {
            if (ws[k] > 0.01) {
              triJointWeights.set(js[k], (triJointWeights.get(js[k]) || 0) + ws[k]);
            }
          }
        }

        let bestJ = -1;
        let bestW = -1;
        for (const [j, w] of triJointWeights) {
          if (j < 0 || j >= bones.length) continue;
          if (
            w > bestW + 0.05 ||
            (Math.abs(w - bestW) <= 0.05 && bestJ >= 0 && boneDepth[j] > boneDepth[bestJ])
          ) {
            bestW = w;
            bestJ = j;
          }
        }
        if (bestJ >= 0) {
          trianglesByJoint[bestJ].push(a, b, c);
        }
      }

      const bindMatrix = mesh.bindMatrix;
      const vTmp = new THREE.Vector3();

      for (let j = 0; j < bones.length; j++) {
        const bone = bones[j];
        if (this.entryByNode.has(bone)) continue;

        const tris = trianglesByJoint[j];
        if (!tris.length) continue;

        // Excluir huesos raíz/apoyo no plegables
        if (bone.userData?.isRoot === true) continue;
        if (ROOT_NAME_RE.test(bone.name)) continue;
        if (!bone.parent?.isBone) continue;

        const track = findAnimationRotationTrack(animations, bone);
        const poseEntry = configPose[bone.name];
        const flapAxis = flapAxisByName.get(bone.name);
        const extras = bone.userData || {};

        // Si es hijo directo de Root_Apoyo, sin extras de bisagra, sin animación y sin giro,
        // es el panel base estacionario (ej. Panel_7 en 123.glb): no se rota como bisagra.
        const isStationaryBase =
          ROOT_NAME_RE.test(bone.parent.name) &&
          !extras.hingeAxis &&
          !track &&
          !poseEntry &&
          !flapAxis &&
          Math.abs(bone.quaternion.w) > 0.9999;
        if (isStationaryBase) continue;

        // 1. Determinar eje de bisagra local y cuaternión de referencia 0°
        let axisLocal = null;
        let zeroQuat = new THREE.Quaternion();
        let hasHingeAxis = false;

        if (Array.isArray(extras.hingeAxis) && extras.hingeAxis.length === 3) {
          axisLocal = new THREE.Vector3(
            extras.hingeAxis[0],
            extras.hingeAxis[1],
            extras.hingeAxis[2],
          );
          if (axisLocal.lengthSq() > 1e-6) {
            axisLocal.normalize();
            hasHingeAxis = true;
          }
        }

        if (!hasHingeAxis && track) {
          const inferred = inferAxisFromTrack(track);
          if (inferred) {
            axisLocal = inferred.axisLocal;
            zeroQuat = inferred.zeroQuat;
            hasHingeAxis = true;
          }
        }

        if (!hasHingeAxis && (flapAxis || (Array.isArray(poseEntry) && poseEntry.length === 1))) {
          const axName = flapAxis || poseEntry[0][0];
          axisLocal = axisVecFromName(axName);
          const restQ = boneRestMap.get(bone.name);
          if (restQ) zeroQuat.copy(restQ);
          hasHingeAxis = true;
        }

        if (!hasHingeAxis) {
          const q = bone.quaternion;
          const sinSq = q.x * q.x + q.y * q.y + q.z * q.z;
          if (sinSq > 1e-4) {
            axisLocal = new THREE.Vector3(q.x, q.y, q.z).normalize();
            hasHingeAxis = true;
          }
        }

        // 2. Calcular centro de bisagra, extremos y dirección del panel en espacio local del hueso
        const invBind = skeleton.boneInverses[j];
        const toBoneLocal = new THREE.Matrix4().multiplyMatrices(invBind, bindMatrix);

        let hingeMidLocal = new THREE.Vector3();
        let hingeP1Local = new THREE.Vector3();
        let hingeP2Local = new THREE.Vector3();
        let panelDirLocal = new THREE.Vector3(1, 0, 0);
        let hingeLength = 0.05;

        if (
          hasHingeAxis &&
          Array.isArray(extras.hingeMidLocal) &&
          extras.hingeMidLocal.length === 3
        ) {
          hingeMidLocal.set(
            extras.hingeMidLocal[0],
            extras.hingeMidLocal[1],
            extras.hingeMidLocal[2],
          );
          hingeLength = Math.max(Number(extras.hingeLength) || 0.05, 0.01);
          hingeP1Local.copy(hingeMidLocal).addScaledVector(axisLocal, -hingeLength * 0.5);
          hingeP2Local.copy(hingeMidLocal).addScaledVector(axisLocal, hingeLength * 0.5);

          if (Array.isArray(extras.panelCenterLocal) && extras.panelCenterLocal.length === 3) {
            panelDirLocal
              .set(
                extras.panelCenterLocal[0],
                extras.panelCenterLocal[1],
                extras.panelCenterLocal[2],
              )
              .sub(hingeMidLocal);
            panelDirLocal.addScaledVector(axisLocal, -panelDirLocal.dot(axisLocal));
            if (panelDirLocal.lengthSq() > 1e-8) {
              panelDirLocal.normalize();
            } else {
              panelDirLocal.copy(this._anyPerpendicular(axisLocal));
            }
          } else {
            panelDirLocal.copy(this._anyPerpendicular(axisLocal));
          }
        } else {
          // Inferir geométricamente desde los vértices en pose de enlace (bind pose)
          const owned = ownedVertsByJoint[j];
          const centroid = new THREE.Vector3();
          let nOwned = 0;
          const ownedPts = [];
          for (const v of owned) {
            vTmp.fromBufferAttribute(posAttr, v).applyMatrix4(toBoneLocal);
            centroid.add(vTmp);
            ownedPts.push(vTmp.clone());
            nOwned++;
          }
          if (nOwned > 0) centroid.divideScalar(nOwned);

          const creasePts = [];
          for (const v of creaseVertsByJoint[j]) {
            vTmp.fromBufferAttribute(posAttr, v).applyMatrix4(toBoneLocal);
            creasePts.push(vTmp.clone());
          }

          if (hasHingeAxis) {
            let refPts = creasePts;
            if (refPts.length < 2 && ownedPts.length > 0) {
              // Seleccionar los vértices del panel más cercanos al eje que pasa por el origen del hueso
              const scored = ownedPts.map((p) => {
                const proj = p.dot(axisLocal);
                const perp = p.clone().addScaledVector(axisLocal, -proj);
                return { p, distSq: perp.lengthSq() };
              });
              scored.sort((a, b) => a.distSq - b.distSq);
              const minD = Math.sqrt(scored[0].distSq);
              const tol = Math.max(minD + 0.006, 0.008);
              refPts = scored.filter((s) => Math.sqrt(s.distSq) <= tol).map((s) => s.p);
            }

            if (refPts.length >= 2) {
              let minT = Infinity;
              let maxT = -Infinity;
              const perpAvg = new THREE.Vector3();
              for (const p of refPts) {
                const t = p.dot(axisLocal);
                if (t < minT) minT = t;
                if (t > maxT) maxT = t;
                perpAvg.add(p).addScaledVector(axisLocal, -t);
              }
              perpAvg.divideScalar(refPts.length);
              const midT = (minT + maxT) * 0.5;
              hingeMidLocal.copy(perpAvg).addScaledVector(axisLocal, midT);
              hingeP1Local.copy(perpAvg).addScaledVector(axisLocal, minT);
              hingeP2Local.copy(perpAvg).addScaledVector(axisLocal, maxT);
              hingeLength = Math.max(maxT - minT, 0.02);
            } else {
              hingeMidLocal.set(0, 0, 0);
              hingeLength = Math.max(centroid.length(), 0.04);
              hingeP1Local.copy(axisLocal).multiplyScalar(-hingeLength * 0.5);
              hingeP2Local.copy(axisLocal).multiplyScalar(hingeLength * 0.5);
            }

            panelDirLocal.copy(centroid).sub(hingeMidLocal);
            panelDirLocal.addScaledVector(axisLocal, -panelDirLocal.dot(axisLocal));
            if (panelDirLocal.lengthSq() > 1e-8) {
              panelDirLocal.normalize();
            } else {
              panelDirLocal.copy(this._anyPerpendicular(axisLocal));
            }
          }
        }

        const initialQuat = bone.quaternion.clone();
        let initialAngleDeg = 0;
        if (hasHingeAxis) {
          const dqInit = zeroQuat.clone().invert().multiply(initialQuat);
          initialAngleDeg = THREE.MathUtils.radToDeg(signedAngleAroundAxis(dqInit, axisLocal));
        }

        const entry = {
          kind: 'skinned',
          node: bone,
          label: formatBoneLabel(bone),
          mesh,
          jointIndex: j,
          triangleIndices: new Uint32Array(tris),
          hasHingeAxis,
          axisLocal,
          zeroQuat,
          hingeMidLocal,
          hingeP1Local,
          hingeP2Local,
          hingeLength,
          panelDirLocal,
          initialQuat,
          initialAngleDeg,
          currentAngleDeg: initialAngleDeg,
        };

        this.entries.push(entry);
        this.entryByNode.set(bone, entry);
      }
    }
  }

  _indexHierarchicalModel(root, regularMeshes, animations) {
    // Recoger nodos pivote (Pivot_hinge_* o cualquier nodo con animación de rotación que tenga mallas hijas)
    const pivotNodes = new Set();
    root.traverse((node) => {
      if (node === root || node.isMesh) return;
      if (/^Pivot_hinge_/i.test(node.name)) {
        pivotNodes.add(node);
      }
    });

    for (const clip of animations || []) {
      for (const track of clip.tracks || []) {
        if (!track.name.endsWith('.quaternion')) continue;
        const baseName = track.name.slice(0, -'.quaternion'.length);
        const found = root.getObjectByName(baseName);
        if (found && !found.isMesh && !ROOT_NAME_RE.test(found.name)) {
          pivotNodes.add(found);
        }
      }
    }

    // Asociar cada malla a su ancestro pivote más cercano
    const meshesByPivot = new Map();
    for (const mesh of regularMeshes) {
      if (/^Hendido_Nucleo/i.test(mesh.name)) continue;
      let cur = mesh.parent;
      while (cur && cur !== root) {
        if (pivotNodes.has(cur)) {
          if (!meshesByPivot.has(cur)) meshesByPivot.set(cur, []);
          meshesByPivot.get(cur).push(mesh);
          break;
        }
        cur = cur.parent;
      }
    }

    for (const [pivot, meshes] of meshesByPivot) {
      if (!meshes.length) continue;
      const track = findAnimationRotationTrack(animations, pivot);
      let axisLocal = null;
      let zeroQuat = new THREE.Quaternion();
      let hasHingeAxis = false;

      if (track) {
        const inferred = inferAxisFromTrack(track);
        if (inferred) {
          axisLocal = inferred.axisLocal;
          zeroQuat = inferred.zeroQuat;
          hasHingeAxis = true;
        }
      }
      if (!hasHingeAxis) {
        const q = pivot.quaternion;
        if (q.x * q.x + q.y * q.y + q.z * q.z > 1e-4) {
          axisLocal = new THREE.Vector3(q.x, q.y, q.z).normalize();
          hasHingeAxis = true;
        }
      }

      // Centroide de las mallas en el espacio local del pivote
      pivot.updateMatrixWorld(true);
      const invPivot = pivot.matrixWorld.clone().invert();
      const box = new THREE.Box3();
      const vTmp = new THREE.Vector3();
      for (const m of meshes) {
        const pos = m.geometry?.attributes?.position;
        if (!pos) continue;
        const mToP = new THREE.Matrix4().multiplyMatrices(invPivot, m.matrixWorld);
        for (let i = 0; i < pos.count; i += Math.max(1, Math.floor(pos.count / 120))) {
          vTmp.fromBufferAttribute(pos, i).applyMatrix4(mToP);
          box.expandByPoint(vTmp);
        }
      }
      const centroid = box.isEmpty() ? new THREE.Vector3(0.05, 0, 0) : box.getCenter(new THREE.Vector3());
      const size = box.isEmpty() ? new THREE.Vector3(0.05, 0.05, 0.05) : box.getSize(new THREE.Vector3());
      const hingeLength = Math.max(size.length() * 0.55, 0.02);

      let hingeMidLocal = new THREE.Vector3();
      let hingeP1Local = new THREE.Vector3();
      let hingeP2Local = new THREE.Vector3();
      let panelDirLocal = new THREE.Vector3(1, 0, 0);

      if (hasHingeAxis) {
        const midProj = centroid.dot(axisLocal);
        hingeMidLocal.copy(axisLocal).multiplyScalar(midProj);
        hingeP1Local.copy(hingeMidLocal).addScaledVector(axisLocal, -hingeLength * 0.5);
        hingeP2Local.copy(hingeMidLocal).addScaledVector(axisLocal, hingeLength * 0.5);
        panelDirLocal.copy(centroid).sub(hingeMidLocal);
        panelDirLocal.addScaledVector(axisLocal, -panelDirLocal.dot(axisLocal));
        if (panelDirLocal.lengthSq() > 1e-8) {
          panelDirLocal.normalize();
        } else {
          panelDirLocal.copy(this._anyPerpendicular(axisLocal));
        }
      }

      const initialQuat = pivot.quaternion.clone();
      let initialAngleDeg = 0;
      if (hasHingeAxis) {
        const dqInit = zeroQuat.clone().invert().multiply(initialQuat);
        initialAngleDeg = THREE.MathUtils.radToDeg(signedAngleAroundAxis(dqInit, axisLocal));
      }

      // Mejor etiqueta usando el nombre del mesh hijo si existe
      const firstMesh = meshes[0];
      const friendlyName = firstMesh?.userData?.face?.name || formatBoneLabel(pivot);

      const entry = {
        kind: 'hierarchical',
        node: pivot,
        label: friendlyName,
        meshes,
        hasHingeAxis,
        axisLocal,
        zeroQuat,
        hingeMidLocal,
        hingeP1Local,
        hingeP2Local,
        hingeLength,
        panelDirLocal,
        initialQuat,
        initialAngleDeg,
        currentAngleDeg: initialAngleDeg,
      };
      this.entries.push(entry);
      this.entryByNode.set(pivot, entry);
    }
  }

  /* --------------------------------------------------- visual del gizmo --- */

  _buildHingeGizmoVisuals() {
    const makeMat = (color, opacity = 1) =>
      new THREE.LineBasicMaterial({
        color,
        transparent: opacity < 1,
        opacity,
        depthTest: false,
        depthWrite: false,
      });

    // 1. Extensión tenue del eje de hendido
    this._axisExtLine = new THREE.Line(
      new THREE.BufferGeometry().setFromPoints([new THREE.Vector3(), new THREE.Vector3()]),
      makeMat(0xfbbf24, 0.55),
    );
    this._axisExtLine.renderOrder = 998;
    this._hingeGroup.add(this._axisExtLine);

    // 2. Cresta principal del eje de hendido (tubo sutil para grosor visible en WebGL)
    this._axisCylinder = new THREE.Mesh(
      new THREE.CylinderGeometry(1, 1, 1, 10),
      new THREE.MeshBasicMaterial({
        color: 0xf59e0b,
        transparent: true,
        opacity: 0.92,
        depthTest: false,
        depthWrite: false,
      }),
    );
    this._axisCylinder.renderOrder = 999;
    this._hingeGroup.add(this._axisCylinder);

    // Punto central del pivote
    this._pivotDot = new THREE.Mesh(
      new THREE.SphereGeometry(1, 16, 16),
      new THREE.MeshBasicMaterial({
        color: 0xfef3c7,
        depthTest: false,
        depthWrite: false,
      }),
    );
    this._pivotDot.renderOrder = 1003;
    this._hingeGroup.add(this._pivotDot);

    // 3. Aro principal 3D (toro delgado + línea nítida)
    this._ringMesh = new THREE.Mesh(
      new THREE.TorusGeometry(1, 0.028, 12, RING_SEGMENTS),
      new THREE.MeshBasicMaterial({
        color: 0x38bdf8,
        transparent: true,
        opacity: 0.92,
        depthTest: false,
        depthWrite: false,
      }),
    );
    this._ringMesh.renderOrder = 1000;
    this._hingeGroup.add(this._ringMesh);

    // 4. Marcas de transportador cada 15° (en plano local XY del aro)
    const tickVerts = [];
    for (let deg = 0; deg < 360; deg += 15) {
      const rad = THREE.MathUtils.degToRad(deg);
      const isMajor = deg % 45 === 0;
      const rIn = isMajor ? 0.84 : 0.92;
      const c = Math.cos(rad);
      const s = Math.sin(rad);
      tickVerts.push(c * rIn, s * rIn, 0, c, s, 0);
    }
    const tickGeo = new THREE.BufferGeometry();
    tickGeo.setAttribute('position', new THREE.Float32BufferAttribute(tickVerts, 3));
    this._ticksLine = new THREE.LineSegments(tickGeo, makeMat(0xe2e8f0, 0.65));
    this._ticksLine.renderOrder = 1001;
    this._hingeGroup.add(this._ticksLine);

    // 5. Sector angular barrido (0° -> θ)
    const sectorPos = new Float32Array(SECTOR_SEGMENTS * 3 * 3);
    const sectorGeo = new THREE.BufferGeometry();
    sectorGeo.setAttribute('position', new THREE.BufferAttribute(sectorPos, 3));
    this._sectorMesh = new THREE.Mesh(
      sectorGeo,
      new THREE.MeshBasicMaterial({
        color: 0x38bdf8,
        transparent: true,
        opacity: 0.24,
        side: THREE.DoubleSide,
        depthTest: false,
        depthWrite: false,
      }),
    );
    this._sectorMesh.renderOrder = 997;
    this._hingeGroup.add(this._sectorMesh);

    // 6. Radio de referencia 0°
    this._refRadiusLine = new THREE.Line(
      new THREE.BufferGeometry().setFromPoints([
        new THREE.Vector3(0, 0, 0),
        new THREE.Vector3(1, 0, 0),
      ]),
      makeMat(0xcbd5e1, 0.5),
    );
    this._refRadiusLine.renderOrder = 1001;
    this._hingeGroup.add(this._refRadiusLine);

    // 7. Radio activo + perilla interactiva
    this._activeRadiusLine = new THREE.Line(
      new THREE.BufferGeometry().setFromPoints([
        new THREE.Vector3(0, 0, 0),
        new THREE.Vector3(1, 0, 0),
      ]),
      makeMat(0x38bdf8, 0.98),
    );
    this._activeRadiusLine.renderOrder = 1002;
    this._hingeGroup.add(this._activeRadiusLine);

    this._handleHalo = new THREE.Mesh(
      new THREE.SphereGeometry(1, 18, 18),
      new THREE.MeshBasicMaterial({
        color: 0xffffff,
        depthTest: false,
        depthWrite: false,
      }),
    );
    this._handleHalo.renderOrder = 1003;
    this._hingeGroup.add(this._handleHalo);

    this._handleKnob = new THREE.Mesh(
      new THREE.SphereGeometry(1, 18, 18),
      new THREE.MeshBasicMaterial({
        color: 0x38bdf8,
        depthTest: false,
        depthWrite: false,
      }),
    );
    this._handleKnob.renderOrder = 1004;
    this._hingeGroup.add(this._handleKnob);

    // Subgrupo que orienta el plano del aro (eje Z local = axisWorld, X = u0, Y = u1)
    this._ringFrame = new THREE.Group();
    this._ringFrame.add(
      this._ringMesh,
      this._ticksLine,
      this._sectorMesh,
      this._refRadiusLine,
      this._activeRadiusLine,
      this._handleHalo,
      this._handleKnob,
    );
    this._hingeGroup.add(this._ringFrame);
  }

  /**
   * Calcula el marco 3D en mundo del gizmo de bisagra para la entrada seleccionada.
   */
  _computeHingeWorldFrame(entry) {
    const node = entry.node;
    node.updateWorldMatrix(true, false);
    const parent = node.parent;
    if (parent) parent.updateWorldMatrix(true, false);

    // Punto medio y extremos del eje (invariantes ante la rotación alrededor de axisLocal)
    const pivotWorld = entry.hingeMidLocal.clone().applyMatrix4(node.matrixWorld);
    const p1World = entry.hingeP1Local.clone().applyMatrix4(node.matrixWorld);
    const p2World = entry.hingeP2Local.clone().applyMatrix4(node.matrixWorld);

    // Eje en coordenadas de mundo (unit)
    const worldRot = new THREE.Quaternion();
    node.getWorldQuaternion(worldRot);
    const axisWorld = entry.axisLocal.clone().applyQuaternion(worldRot).normalize();

    // Dirección 0° en coordenadas de mundo: rotar `panelDirLocal` por (parentWorldQ * zeroQuat)
    const parentWorldQ = new THREE.Quaternion();
    if (parent) parent.getWorldQuaternion(parentWorldQ);
    const zeroWorldQ = parentWorldQ.multiply(entry.zeroQuat);
    const u0 = entry.panelDirLocal.clone().applyQuaternion(zeroWorldQ);
    u0.addScaledVector(axisWorld, -u0.dot(axisWorld));
    if (u0.lengthSq() < 1e-8) {
      u0.copy(this._anyPerpendicular(axisWorld));
    } else {
      u0.normalize();
    }
    const u1 = new THREE.Vector3().crossVectors(axisWorld, u0).normalize();

    // Radio en mundo para tamaño constante en pantalla (~64-78 px)
    const rect = this.canvas.getBoundingClientRect();
    const minSide = Math.max(200, Math.min(rect.width, rect.height));
    const desiredPx = THREE.MathUtils.clamp(minSide * 0.14, 52, 78);
    const camPos = this.camera.getWorldPosition(new THREE.Vector3());
    const camDir = this.camera.getWorldDirection(new THREE.Vector3());
    const depth = Math.max(0.05, pivotWorld.clone().sub(camPos).dot(camDir));
    const halfFovRad = THREE.MathUtils.degToRad(this.camera.fov * 0.5);
    const worldHeightAtDepth = 2 * depth * Math.tan(halfFovRad);
    const worldPerPx = worldHeightAtDepth / Math.max(1, rect.height);
    const radiusWorld = Math.max(desiredPx * worldPerPx, 0.01);

    return {
      pivotWorld,
      p1World,
      p2World,
      axisWorld,
      u0,
      u1,
      radiusWorld,
      radiusPx: desiredPx,
      worldPerPx,
    };
  }

  _updateHingeGizmoVisuals() {
    const entry = this.selected;
    if (!entry || !entry.hasHingeAxis) return;

    const frame = this._computeHingeWorldFrame(entry);
    this._lastFrame = frame;

    const { pivotWorld, p1World, p2World, axisWorld, u0, u1, radiusWorld, worldPerPx } = frame;
    const thetaRad = THREE.MathUtils.degToRad(entry.currentAngleDeg);

    // Orientar el frame del aro (X = u0, Y = u1, Z = axisWorld)
    this._ringFrame.position.copy(pivotWorld);
    this._tmpM4.makeBasis(u0, u1, axisWorld);
    this._ringFrame.quaternion.setFromRotationMatrix(this._tmpM4);
    this._ringFrame.scale.setScalar(radiusWorld);

    // Color dinámico según estado (arrastrando / hover / positivo / negativo)
    const isDragging = Boolean(this._drag);
    const activeColor = isDragging
      ? 0xfacc15
      : this._overGizmo
        ? 0x7dd3fc
        : entry.currentAngleDeg < -0.5
          ? 0xf97316
          : 0x38bdf8;

    this._ringMesh.material.color.setHex(activeColor);
    this._activeRadiusLine.material.color.setHex(activeColor);
    this._handleKnob.material.color.setHex(activeColor);
    this._sectorMesh.material.color.setHex(activeColor);

    // Radio activo + perilla en ángulo thetaRad
    const hx = Math.cos(thetaRad);
    const hy = Math.sin(thetaRad);
    const activePos = this._activeRadiusLine.geometry.attributes.position;
    activePos.setXYZ(1, hx, hy, 0);
    activePos.needsUpdate = true;

    const knobScale = isDragging ? 0.145 : this._overGizmo ? 0.13 : 0.11;
    this._handleKnob.position.set(hx, hy, 0);
    this._handleKnob.scale.setScalar(knobScale);
    this._handleHalo.position.set(hx, hy, 0);
    this._handleHalo.scale.setScalar(knobScale * 1.26);

    // Actualizar abanico del sector angular (0 -> thetaRad)
    const secAttr = this._sectorMesh.geometry.attributes.position;
    const arr = secAttr.array;
    if (Math.abs(thetaRad) > 0.005) {
      this._sectorMesh.visible = true;
      for (let i = 0; i < SECTOR_SEGMENTS; i++) {
        const a0 = (thetaRad * i) / SECTOR_SEGMENTS;
        const a1 = (thetaRad * (i + 1)) / SECTOR_SEGMENTS;
        const o = i * 9;
        arr[o] = 0;
        arr[o + 1] = 0;
        arr[o + 2] = 0;
        arr[o + 3] = Math.cos(a0);
        arr[o + 4] = Math.sin(a0);
        arr[o + 5] = 0;
        arr[o + 6] = Math.cos(a1);
        arr[o + 7] = Math.sin(a1);
        arr[o + 8] = 0;
      }
      secAttr.needsUpdate = true;
    } else {
      this._sectorMesh.visible = false;
    }

    // Actualizar línea física de hendido + extensión
    const segDir = p2World.clone().sub(p1World);
    const segLen = segDir.length();
    const axisDir = segLen > 1e-6 ? segDir.clone().divideScalar(segLen) : axisWorld.clone();

    const extHalf = Math.max(segLen * 0.5, radiusWorld * 0.45) + radiusWorld * 0.55;
    const extA = pivotWorld.clone().addScaledVector(axisDir, -extHalf);
    const extB = pivotWorld.clone().addScaledVector(axisDir, extHalf);
    const extPos = this._axisExtLine.geometry.attributes.position;
    extPos.setXYZ(0, extA.x, extA.y, extA.z);
    extPos.setXYZ(1, extB.x, extB.y, extB.z);
    extPos.needsUpdate = true;

    const cylLen = Math.max(segLen, radiusWorld * 0.65);
    const cylRad = Math.max(worldPerPx * 2.0, radiusWorld * 0.022);
    this._axisCylinder.position.copy(pivotWorld);
    this._axisCylinder.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), axisDir);
    this._axisCylinder.scale.set(cylRad, cylLen, cylRad);

    this._pivotDot.position.copy(pivotWorld);
    this._pivotDot.scale.setScalar(Math.max(worldPerPx * 4.2, radiusWorld * 0.055));

    // Posicionar etiqueta flotante de grados junto a la perilla
    const handleWorld = pivotWorld
      .clone()
      .addScaledVector(u0, hx * radiusWorld)
      .addScaledVector(u1, hy * radiusWorld);
    const handleScreen = this._projectToScreen(handleWorld);
    if (handleScreen) {
      const sign = entry.currentAngleDeg > 0.05 ? '+' : '';
      this._badge.textContent = `${entry.label} · ${sign}${entry.currentAngleDeg.toFixed(1)}°`;
      this._badge.dataset.dragging = isDragging ? 'true' : 'false';
      this._badge.hidden = false;
      const rect = this.canvas.getBoundingClientRect();
      const bw = this._badge.offsetWidth || 120;
      const bh = this._badge.offsetHeight || 26;
      const bx = THREE.MathUtils.clamp(handleScreen.x + 14, 8, Math.max(8, rect.width - bw - 8));
      const by = THREE.MathUtils.clamp(handleScreen.y - 16, 8, Math.max(8, rect.height - bh - 8));
      this._badge.style.transform = `translate3d(${Math.round(bx)}px, ${Math.round(by)}px, 0)`;
    } else {
      this._badge.hidden = true;
    }
  }

  /* --------------------------------------------------- interacción UX --- */

  _onPointerDown(event) {
    if (!this.enabled || !this.hasSkeleton) return;
    if (event.button !== 0 && event.pointerType === 'mouse') return;

    // Si estamos en modo 3D libre sobre un eje del TransformControls, no interceptar ni seleccionar
    if (this.mode === 'free3d' && this._transformControls.axis) {
      this._pointerDown = null;
      return;
    }

    const pt = this._clientToCanvas(event);
    this._pointerDown = { x: pt.x, y: pt.y, pointerId: event.pointerId, time: performance.now() };

    // Prioridad 1: comprobar impacto directo sobre el gizmo de bisagra 3D
    if (this.selected && this.mode === 'hinge' && this.selected.hasHingeAxis && this._lastFrame) {
      const hit = this._hitTestHingeGizmo(pt.x, pt.y, event.pointerType === 'touch');
      if (hit) {
        event.stopImmediatePropagation();
        event.preventDefault();
        this._pointerDown = null;
        this._startHingeDrag(event, pt, hit);
        return;
      }
    }
  }

  _onPointerMove(event) {
    if (!this.enabled || !this.hasSkeleton) return;
    const pt = this._clientToCanvas(event);

    if (this._drag && event.pointerId === this._drag.pointerId) {
      event.preventDefault();
      this._updateHingeDrag(event, pt);
      return;
    }

    // No hacer hover mientras se arrastra la cámara o TransformControls
    if (event.buttons !== 0 || this._transformControls.dragging) return;

    const now = performance.now();
    if (now - this._lastHoverCheck < 28) return;
    this._lastHoverCheck = now;

    // 1. Hover sobre el gizmo de bisagra
    if (this.selected && this.mode === 'hinge' && this.selected.hasHingeAxis && this._lastFrame) {
      const over = Boolean(this._hitTestHingeGizmo(pt.x, pt.y, false));
      if (over !== this._overGizmo) {
        this._overGizmo = over;
        this._updateCursor();
      }
      if (over) {
        this._setHovered(null);
        return;
      }
    } else {
      this._overGizmo = false;
    }

    // 2. Hover sutil sobre áreas/paneles rotables (solo escritorio con puntero fino)
    if (event.pointerType === 'mouse') {
      const rect = this.canvas.getBoundingClientRect();
      if (pt.x >= 0 && pt.y >= 0 && pt.x <= rect.width && pt.y <= rect.height) {
        const picked = this._pickEntryAt(pt.x, pt.y);
        this._setHovered(picked === this.selected ? null : picked);
      } else {
        this._setHovered(null);
      }
    }
  }

  _onPointerUp(event) {
    if (this._drag && event.pointerId === this._drag.pointerId) {
      this._endHingeDrag();
      this._pointerDown = null;
      return;
    }

    if (!this.enabled || !this.hasSkeleton || !this._pointerDown) {
      this._pointerDown = null;
      return;
    }

    if (event.pointerId !== this._pointerDown.pointerId) return;

    const pt = this._clientToCanvas(event);
    const moved = Math.hypot(pt.x - this._pointerDown.x, pt.y - this._pointerDown.y);
    const elapsed = performance.now() - this._pointerDown.time;
    this._pointerDown = null;

    // Un clic/toque limpio (< 7 px y < 450 ms) selecciona el área bajo el cursor
    if (moved < 7 && elapsed < 450 && !this._transformControls.dragging) {
      const picked = this._pickEntryAt(pt.x, pt.y);
      this._setHovered(null);
      this.selectEntry(picked);
    }
  }

  _onPointerLeave() {
    if (!this._drag) {
      this._overGizmo = false;
      this._setHovered(null);
      this._updateCursor();
    }
  }

  _hitTestHingeGizmo(px, py, isTouch) {
    const frame = this._lastFrame;
    const entry = this.selected;
    if (!frame || !entry) return null;

    const { pivotWorld, u0, u1, radiusWorld } = frame;
    const thetaRad = THREE.MathUtils.degToRad(entry.currentAngleDeg);

    const handleWorld = pivotWorld
      .clone()
      .addScaledVector(u0, Math.cos(thetaRad) * radiusWorld)
      .addScaledVector(u1, Math.sin(thetaRad) * radiusWorld);

    const pivot2d = this._projectToScreen(pivotWorld);
    const handle2d = this._projectToScreen(handleWorld);
    if (!pivot2d || !handle2d) return null;

    const pad = isTouch ? 12 : 0;

    // 1. Perilla circular
    if (Math.hypot(px - handle2d.x, py - handle2d.y) <= 18 + pad) {
      return { part: 'handle', grabPhi: thetaRad };
    }

    // 2. Radio activo
    if (distPointToSegment2D(px, py, pivot2d.x, pivot2d.y, handle2d.x, handle2d.y) <= 10 + pad) {
      return { part: 'radius', grabPhi: thetaRad };
    }

    // 3. Aro 3D completo (muestreado en 64 segmentos)
    const steps = 64;
    let prev = null;
    let bestDist = Infinity;
    let bestPhi = thetaRad;
    for (let i = 0; i <= steps; i++) {
      const phi = (i / steps) * Math.PI * 2;
      const wp = pivotWorld
        .clone()
        .addScaledVector(u0, Math.cos(phi) * radiusWorld)
        .addScaledVector(u1, Math.sin(phi) * radiusWorld);
      const sp = this._projectToScreen(wp);
      if (prev && sp) {
        const d = distPointToSegment2D(px, py, prev.x, prev.y, sp.x, sp.y);
        if (d < bestDist) {
          bestDist = d;
          bestPhi = phi;
        }
      }
      prev = sp;
    }

    if (bestDist <= 13 + pad) {
      return { part: 'ring', grabPhi: bestPhi };
    }
    return null;
  }

  _startHingeDrag(event, pt, hit) {
    this.onManualEdit();
    this.orbitControls.enabled = false;
    try {
      this.canvas.setPointerCapture(event.pointerId);
    } catch (_) {}

    const frame = this._computeHingeWorldFrame(this.selected);
    this._lastFrame = frame;

    const ray = this._screenRay(pt.x, pt.y);
    const dotAxis = ray.direction.dot(frame.axisWorld);
    const usePlanar = Math.abs(dotAxis) >= 0.22;

    let prevPhi = hit.grabPhi;
    if (usePlanar) {
      const hitPhi = this._rayPlaneAngle(ray, frame);
      if (hitPhi !== null) prevPhi = hitPhi;
    }

    // Tangente en pantalla para el fallback cuando el aro se mira de canto
    const tangent3d = frame.u1
      .clone()
      .multiplyScalar(Math.cos(hit.grabPhi))
      .addScaledVector(frame.u0, -Math.sin(hit.grabPhi));
    const grabWorld = frame.pivotWorld
      .clone()
      .addScaledVector(frame.u0, Math.cos(hit.grabPhi) * frame.radiusWorld)
      .addScaledVector(frame.u1, Math.sin(hit.grabPhi) * frame.radiusWorld);
    const pA = this._projectToScreen(grabWorld);
    const pB = this._projectToScreen(
      grabWorld.clone().addScaledVector(tangent3d, frame.radiusWorld * 0.25),
    );
    let screenTangent = new THREE.Vector2(0, -1);
    if (pA && pB) {
      const dx = pB.x - pA.x;
      const dy = pB.y - pA.y;
      const len = Math.hypot(dx, dy);
      if (len > 1e-3) screenTangent.set(dx / len, dy / len);
    }

    this._drag = {
      pointerId: event.pointerId,
      frame,
      usePlanar,
      prevPhi,
      prevX: pt.x,
      prevY: pt.y,
      screenTangent,
      accumAngleDeg: this.selected.currentAngleDeg,
    };

    this._updateCursor();
  }

  _updateHingeDrag(event, pt) {
    const drag = this._drag;
    if (!drag || !this.selected) return;

    let dRad = 0;
    if (drag.usePlanar) {
      const ray = this._screenRay(pt.x, pt.y);
      const nowPhi = this._rayPlaneAngle(ray, drag.frame);
      if (nowPhi !== null) {
        dRad = wrapPi(nowPhi - drag.prevPhi);
        drag.prevPhi = nowPhi;
      }
    } else {
      const dx = pt.x - drag.prevX;
      const dy = pt.y - drag.prevY;
      dRad = (dx * drag.screenTangent.x + dy * drag.screenTangent.y) / Math.max(32, drag.frame.radiusPx);
    }

    drag.prevX = pt.x;
    drag.prevY = pt.y;
    drag.accumAngleDeg = THREE.MathUtils.clamp(
      drag.accumAngleDeg + THREE.MathUtils.radToDeg(dRad),
      -180,
      180,
    );

    const applied = snapAngleDeg(drag.accumAngleDeg, {
      shiftKey: event.shiftKey,
      ctrlKey: event.ctrlKey,
    });
    this._applyHingeAngle(this.selected, applied);
    this._emitChange();
  }

  _endHingeDrag() {
    if (!this._drag) return;
    try {
      this.canvas.releasePointerCapture(this._drag.pointerId);
    } catch (_) {}
    this._drag = null;
    this.orbitControls.enabled = true;
    this._updateCursor();
  }

  _rayPlaneAngle(ray, frame) {
    const denom = ray.direction.dot(frame.axisWorld);
    if (Math.abs(denom) < 1e-4) return null;
    const t = frame.pivotWorld.clone().sub(ray.origin).dot(frame.axisWorld) / denom;
    if (t < 0) return null;
    const hit = ray.origin.clone().addScaledVector(ray.direction, t).sub(frame.pivotWorld);
    return Math.atan2(hit.dot(frame.u1), hit.dot(frame.u0));
  }

  _applyHingeAngle(entry, angleDeg) {
    const rad = THREE.MathUtils.degToRad(angleDeg);
    this._tmpQ1.setFromAxisAngle(entry.axisLocal, rad);
    entry.node.quaternion.copy(entry.zeroQuat).multiply(this._tmpQ1);
    entry.currentAngleDeg = angleDeg;
    this._markSkinnedBoundsDirty();
  }

  _syncSelectedAngleFromBone() {
    const entry = this.selected;
    if (!entry || !entry.hasHingeAxis) return;
    const dq = entry.zeroQuat.clone().invert().multiply(entry.node.quaternion);
    entry.currentAngleDeg = THREE.MathUtils.radToDeg(signedAngleAroundAxis(dq, entry.axisLocal));
  }

  /* --------------------------------------------------- raycasting / pick --- */

  _pickEntryAt(px, py) {
    if (!this.pickMeshes.length) return null;

    // Actualizar esqueletos y esferas envolventes para que SkinnedMesh.raycast acierte en la pose actual
    for (const sm of this.skinnedMeshes) {
      sm.updateMatrixWorld(true);
      sm.skeleton?.update();
      sm.computeBoundingSphere();
    }

    const rect = this.canvas.getBoundingClientRect();
    this._pointerNdc.x = (px / Math.max(1, rect.width)) * 2 - 1;
    this._pointerNdc.y = -(py / Math.max(1, rect.height)) * 2 + 1;
    this._raycaster.setFromCamera(this._pointerNdc, this.camera);

    const hits = this._raycaster.intersectObjects(this.pickMeshes, false);
    if (!hits.length) return null;

    for (const hit of hits) {
      const obj = hit.object;

      if (obj.isSkinnedMesh && hit.face) {
        const entry = this._resolveSkinnedHit(obj, hit.face);
        if (entry) return entry;
        // Si golpeó el panel base estacionario (no rotable), dejamos de atravesar
        return null;
      }

      // Modelo jerárquico multi-malla
      let cur = obj.parent;
      while (cur) {
        if (this.entryByNode.has(cur)) return this.entryByNode.get(cur);
        cur = cur.parent;
      }
      return null;
    }
    return null;
  }

  _resolveSkinnedHit(mesh, face) {
    const idxAttr = mesh.geometry?.attributes?.skinIndex;
    const wgtAttr = mesh.geometry?.attributes?.skinWeight;
    const bones = mesh.skeleton?.bones;
    if (!idxAttr || !wgtAttr || !bones) return null;

    const weights = new Map();
    for (const v of [face.a, face.b, face.c]) {
      const js = [idxAttr.getX(v), idxAttr.getY(v), idxAttr.getZ(v), idxAttr.getW(v)];
      const ws = [wgtAttr.getX(v), wgtAttr.getY(v), wgtAttr.getZ(v), wgtAttr.getW(v)];
      for (let k = 0; k < 4; k++) {
        if (ws[k] > 0.01) {
          weights.set(js[k], (weights.get(js[k]) || 0) + ws[k]);
        }
      }
    }

    // Preferir el hueso rotable con mayor peso total en el triángulo
    let bestEntry = null;
    let bestW = 0;
    let totalW = 0;
    for (const [j, w] of weights) {
      totalW += w;
      const bone = bones[j];
      const entry = bone ? this.entryByNode.get(bone) : null;
      if (entry && w > bestW) {
        bestW = w;
        bestEntry = entry;
      }
    }

    // Exigir que el hueso rotable tenga peso significativo en el triángulo (evita clicar lejos en la base fija)
    if (bestEntry && totalW > 0 && bestW / totalW >= 0.34) {
      return bestEntry;
    }
    return null;
  }

  /* --------------------------------------------------- overlays / UI --- */

  _createOverlayForEntry(entry, colorHex, opacity) {
    const mat = new THREE.MeshBasicMaterial({
      color: colorHex,
      transparent: true,
      opacity,
      depthWrite: false,
      polygonOffset: true,
      polygonOffsetFactor: -2,
      polygonOffsetUnits: -2,
      side: THREE.DoubleSide,
    });

    if (entry.kind === 'skinned') {
      const srcGeo = entry.mesh.geometry;
      const srcPos = srcGeo.attributes.position;
      const srcIdx = srcGeo.attributes.skinIndex;
      const srcWgt = srcGeo.attributes.skinWeight;

      // Extraer subconjunto compacto e independiente de vértices para nunca interferir
      // con los GPU buffers de la malla original al hacer dispose() del overlay.
      const remap = new Map();
      const compactIndices = new Uint32Array(entry.triangleIndices.length);
      const uniqueVerts = [];
      for (let i = 0; i < entry.triangleIndices.length; i++) {
        const v = entry.triangleIndices[i];
        let nv = remap.get(v);
        if (nv === undefined) {
          nv = uniqueVerts.length;
          remap.set(v, nv);
          uniqueVerts.push(v);
        }
        compactIndices[i] = nv;
      }

      const n = uniqueVerts.length;
      const posArr = new Float32Array(n * 3);
      const skinIdxArr = new Uint16Array(n * 4);
      const skinWgtArr = new Float32Array(n * 4);
      for (let i = 0; i < n; i++) {
        const v = uniqueVerts[i];
        posArr[i * 3] = srcPos.getX(v);
        posArr[i * 3 + 1] = srcPos.getY(v);
        posArr[i * 3 + 2] = srcPos.getZ(v);
        skinIdxArr[i * 4] = srcIdx.getX(v);
        skinIdxArr[i * 4 + 1] = srcIdx.getY(v);
        skinIdxArr[i * 4 + 2] = srcIdx.getZ(v);
        skinIdxArr[i * 4 + 3] = srcIdx.getW(v);
        skinWgtArr[i * 4] = srcWgt.getX(v);
        skinWgtArr[i * 4 + 1] = srcWgt.getY(v);
        skinWgtArr[i * 4 + 2] = srcWgt.getZ(v);
        skinWgtArr[i * 4 + 3] = srcWgt.getW(v);
      }

      const overlayGeo = new THREE.BufferGeometry();
      overlayGeo.setAttribute('position', new THREE.BufferAttribute(posArr, 3));
      overlayGeo.setAttribute('skinIndex', new THREE.BufferAttribute(skinIdxArr, 4));
      overlayGeo.setAttribute('skinWeight', new THREE.BufferAttribute(skinWgtArr, 4));
      overlayGeo.setIndex(new THREE.BufferAttribute(compactIndices, 1));

      const overlay = new THREE.SkinnedMesh(overlayGeo, mat);
      overlay.name = 'BoneHighlightOverlay';
      overlay.frustumCulled = false;
      overlay.renderOrder = 10;
      overlay.raycast = () => {}; // No intercepta raycasting
      overlay.bind(entry.mesh.skeleton, entry.mesh.bindMatrix);
      (entry.mesh.parent || this.scene).add(overlay);
      return { object: overlay, geometry: overlayGeo, material: mat };
    }

    // Jerárquico multi-malla
    const group = new THREE.Group();
    group.name = 'BoneHighlightOverlay';
    const clones = [];
    for (const m of entry.meshes) {
      const om = new THREE.Mesh(m.geometry, mat);
      om.position.copy(m.position);
      om.quaternion.copy(m.quaternion);
      om.scale.copy(m.scale);
      om.renderOrder = 10;
      om.raycast = () => {};
      (m.parent || group).add(om);
      clones.push(om);
    }
    return { object: null, clones, material: mat };
  }

  _clearOverlay(propName) {
    const ov = this[propName];
    if (!ov) return;
    if (ov.object) ov.object.removeFromParent();
    if (ov.clones) {
      for (const c of ov.clones) c.removeFromParent();
    }
    if (ov.geometry) ov.geometry.dispose();
    if (ov.material) ov.material.dispose();
    this[propName] = null;
  }

  _setHovered(entry) {
    if (this.hovered === entry) return;
    this.hovered = entry || null;
    this._clearOverlay('_hoverOverlay');
    if (this.hovered) {
      this._hoverOverlay = this._createOverlayForEntry(this.hovered, 0x7dd3fc, 0.14);
    }
    this._updateCursor();
  }

  _syncGizmoAttachment() {
    if (!this.selected || !this.enabled) {
      this._hingeGroup.visible = false;
      this._badge.hidden = true;
      this._detachTransformControls();
      return;
    }

    if (this.mode === 'free3d' || !this.selected.hasHingeAxis) {
      this._hingeGroup.visible = false;
      this._badge.hidden = true;
      this._transformControls.attach(this.selected.node);
      this._transformControls.enabled = true;
      this._transformControlsHelper.visible = true;
    } else {
      this._detachTransformControls();
      this._hingeGroup.visible = true;
    }
  }

  _detachTransformControls() {
    this._transformControls.detach();
    this._transformControls.enabled = false;
    this._transformControlsHelper.visible = false;
  }

  _markSkinnedBoundsDirty() {
    for (const sm of this.skinnedMeshes) {
      sm.boundingBox = null;
      sm.boundingSphere = null;
    }
  }

  _updateCursor() {
    if (this._drag) {
      this.canvas.style.cursor = 'grabbing';
    } else if (this._overGizmo) {
      this.canvas.style.cursor = 'grab';
    } else if (this.hovered && this.enabled) {
      this.canvas.style.cursor = 'pointer';
    } else {
      this.canvas.style.cursor = '';
    }
  }

  _emitChange() {
    this.onChange({
      hasSkeleton: this.hasSkeleton,
      enabled: this.enabled,
      mode: this.mode,
      count: this.entries.length,
      selected: this.selected
        ? {
            label: this.selected.label,
            name: this.selected.node.name,
            hasHingeAxis: this.selected.hasHingeAxis,
            angleDeg: this.selected.currentAngleDeg,
          }
        : null,
    });
  }

  /* ------------------------------------------------------------- utils --- */

  _clientToCanvas(event) {
    const rect = this.canvas.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  _screenRay(px, py) {
    const rect = this.canvas.getBoundingClientRect();
    this._pointerNdc.x = (px / Math.max(1, rect.width)) * 2 - 1;
    this._pointerNdc.y = -(py / Math.max(1, rect.height)) * 2 + 1;
    this._raycaster.setFromCamera(this._pointerNdc, this.camera);
    return this._raycaster.ray.clone();
  }

  _projectToScreen(worldPos) {
    const v = worldPos.clone().project(this.camera);
    if (v.z < -1 || v.z > 1) return null;
    const rect = this.canvas.getBoundingClientRect();
    return {
      x: (v.x * 0.5 + 0.5) * rect.width,
      y: (-v.y * 0.5 + 0.5) * rect.height,
    };
  }

  _anyPerpendicular(axis) {
    const ref = Math.abs(axis.y) < 0.9 ? new THREE.Vector3(0, 1, 0) : new THREE.Vector3(1, 0, 0);
    return new THREE.Vector3().crossVectors(axis, ref).normalize();
  }

  _disposeGroup(group) {
    group.traverse((child) => {
      child.geometry?.dispose();
      if (child.material) {
        if (Array.isArray(child.material)) child.material.forEach((m) => m.dispose());
        else child.material.dispose();
      }
    });
  }
}
