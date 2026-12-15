# Especificación Técnica de Implementación: Gizmo 3D sobre Eje (estilo Blender), Fotogramas Clave Solapables, Zoom 3D al Puntero y Deshacer 3D

> [!IMPORTANT]
> **Propósito de este documento:** Guía técnica autocontenida y exhaustiva para que otra IA o desarrollador reproduzca con exactitud en una aplicación paralela (stack `eframe` + `egui 0.31` + Rust, o equivalente) todos los cambios arquitectónicos, matemáticos, visuales, de interacción y de pruebas aplicados en `troqueles-vicente-2`.

---

## 0. Visión General de la Arquitectura

Los cambios afectan a tres módulos principales:
- **Motor cinemático 3D y exportación GLB:** [fold_3d.rs](file:///d:/MIS%20PROYECTOS/troqueles-vicente-2/src/fold_3d.rs)
- **Visor 3D interactivo, Gizmo sobre eje y Dope Sheet:** [viewport_3d.rs](file:///d:/MIS%20PROYECTOS/troqueles-vicente-2/src/viewport_3d.rs)
- **Estado de aplicación, historial Undo/Redo 3D y atajos:** [app.rs](file:///d:/MIS%20PROYECTOS/troqueles-vicente-2/src/app.rs)

```mermaid
flowchart LR
    A["app.rs (Estado 3D + FoldTrack + Undo/Redo 3D)"] -->|"FoldOptions + keyframe_tracks + root_face_id"| B["fold_3d.rs (Cinemática + Hinge3D + GLB)"]
    B -->|"FoldedMesh3D (tris + hinges_3d)"| C["viewport_3d.rs (Gizmo Eje + Dope Sheet + Zoom Z)"]
    C -->|"Viewport3DResult (ángulos, claves, undo_start, picks)"| A
```

### Resumen de funcionalidades cubiertas
1. **Gizmo 3D de rotación estilo Blender anclado sobre el eje de hendido** (*no sobre el centroide del área*), con tamaño constante en pantalla, arrastre dual (rueda 3D + fallback tangencial de canto) y snapping configurable.
2. **Fotogramas clave multipista solapables (Dope Sheet)** para que un doblez pueda empezar antes de que concluya otro o tener múltiples tramos (ej. `0° → 110° → 90°`).
3. **Selección (simple y múltiple) y borrado de fotogramas clave** (clic, `Shift/Ctrl+Clic`, `Supr/Retroceso`, botón `Borrar clave`, clic derecho directo sobre el rombo).
4. **Regla estricta "cero animaciones no solicitadas"** y corrección de doblez fantasma cuando `Apoyo != BASE`.
5. **Zoom 3D con la tecla `Z` / `Shift+Z` dirigido a la zona exacta bajo el puntero del ratón** (perspectiva y ortogonal).
6. **Botón `90°`** en un clic en las barras 3D + eliminación de glifos no soportados (`◆` → `□`) + corrección de recorte lateral y **ampliación de tipografía y alturas** en toda la zona inferior 3D.
7. **Pila completa de `Undo` / `Redo` 3D** conectada a los botones superiores de la barra de herramientas y a `Ctrl+Z` / `Ctrl+Y` / `Ctrl+Shift+Z` (un único paso por gesto continuo de arrastre).

---

## 1. Motor Cinemático 3D por Eje de Hendido y Multi-Fotogramas Clave (`src/fold_3d.rs`)

### 1.1 Fundamento Matemático: Invariancia del Ángulo Diedro bajo Cambio de `Apoyo`

En un troquel plano sobre `Z = 0` (interior `+Z`, exterior `-Z`), un doblez no es propiedad intrínseca de una cara, sino de su **bisagra (eje de hendido)** entre dos caras adyacentes `U` y `V`:
- Si `U` está fija y `V` gira alrededor del vector unitario de eje $\vec{u}$ (orientado tal que $\vec{u} \times (\vec{c}_V - \vec{p}_1) \ge 0$) un ángulo $+\theta$, entonces `V` se levanta hacia `+Z`.
- Si invertimos el soporte (`Apoyo` pasa a `V`) y re-enraizamos el árbol de bisagras en `V`, el eje orientado hacia `U` es $-\vec{u}$, y la inversa de la transformación rígida cumple:
  $$R(\vec{u}, +\theta)^{-1} = R(\vec{u}, -\theta) = R(-\vec{u}, +\theta)$$
- Por tanto, **el mismo ángulo con signo $+\theta$** produce exactamente el mismo sólido 3D rígido al cambiar de `Apoyo`, permitiendo almacenar el ángulo en la bisagra canónica (`canonical_face_id`) mientras visualmente el gizmo y el movimiento se muestran sobre la cara móvil (`child_face_id`) respecto al `Apoyo` actual (`parent_face_id`).

### 1.2 Estructuras de Datos Nuevas en `fold_3d.rs`

```rust
/// Un fotograma clave en la línea de tiempo normalizada t ∈ [0.0, 1.0] con ángulo con signo [-180°, +180°].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoldKeyframe {
    pub t: f64,
    pub angle_deg: f64,
}

/// Pista multi-fotograma clave para un eje/panel canónico.
#[derive(Debug, Clone, Copy)]
pub struct FoldKeyframeTrack<'a> {
    pub face_id: usize,
    pub keyframes: &'a [FoldKeyframe],
}

/// Enlace 2D del árbol de bisagras orientado desde el `Apoyo` actual (`support_root`).
#[derive(Debug, Clone, Copy)]
pub struct PlanarHingeLink {
    pub parent_face_id: usize,    // Lado estacionario (hacia Apoyo)
    pub child_face_id: usize,     // Lado móvil (lejos de Apoyo)
    pub canonical_face_id: usize, // ID canónico en el árbol de base_face_id
    pub p1_2d: Vec2,
    pub p2_2d: Vec2,
    pub mid_2d: Vec2,
}

/// Descriptor geométrico y cinemático 3D de una bisagra en la pose actual (entrada del Gizmo 3D).
#[derive(Debug, Clone, Copy)]
pub struct Hinge3D {
    pub parent_face_id: usize,
    pub child_face_id: usize,
    pub canonical_face_id: usize,
    pub mid_2d: Vec2,
    pub p1_3d: Vec3,           // Extremo 1 del eje completo en mundo 3D
    pub p2_3d: Vec3,           // Extremo 2 del eje completo en mundo 3D
    pub pivot_3d: Vec3,        // Punto medio exacto sobre el eje: (p1_3d + p2_3d) * 0.5
    pub axis_3d: Vec3,         // Eje unitario 3D (regla mano derecha: +θ = pliegue valle)
    pub ref_zero_dir_3d: Vec3, // Vector unitario ⊥ axis_3d en el plano del padre (dirección 0°)
    pub child_dir_3d: Vec3,    // Vector unitario ⊥ axis_3d en el plano del hijo (dirección actual θ)
    pub current_angle_deg: f64,
}
```

Añadir en `FoldOptions<'a>`:
```rust
pub keyframe_tracks: &'a [FoldKeyframeTrack<'a>],
```
Y añadir en `FoldedMesh3D`:
```rust
pub hinges_3d: Vec<Hinge3D>,
```

### 1.3 Evaluación Multi-Fotograma Clave (`eval_keyframes_deg`)
- Si `keyframes` está vacío → `0.0`.
- Si `t <= keyframes[0].t` → mantiene `keyframes[0].angle_deg`.
- Si `t >= keyframes.last().t` → mantiene `keyframes.last().angle_deg`.
- Entre dos fotogramas consecutivos `k0` y `k1`: interpolación lineal exacta:
  $$u = \operatorname{clamp}\!\left(\frac{t - k_0.t}{k_1.t - k_0.t},\, 0,\, 1\right), \qquad \theta = k_0.\text{angle\_deg} + (k_1.\text{angle\_deg} - k_0.\text{angle\_deg}) \cdot u$$

### 1.4 Construcción del Árbol de Bisagras y Fusión de Hendidos Colineales (`compute_hinge_links`)
1. **Fusión de sub-segmentos colineales (`merged_crease_2d`):** si una línea de hendido entre las mismas dos caras `(u, v)` fue partida por vértices intermedios en varios `FoldHinge`, tomar el segmento más largo como dirección base `dir`, proyectar todos los segmentos colineales (distancia perpendicular $\le 0.6\text{ mm}$ y $|\vec{d}_1 \cdot \vec{d}_2| \ge 0.998$) y extender `[min_t, max_t]`. Así el gizmo siempre se centra en el punto medio del hendido completo.
2. **BFS canónico desde `fold_root`** (`planar.base_face_id`) preservando el orden exacto de vecinos de `planar.hinges`, asignando `canonical_face_id = canon_child` a cada arista del árbol generador (y procesando islas desconectadas si existen).
3. **Re-orientación BFS desde `support_root`** usando exclusivamente las aristas del árbol generador canónico, orientando `(p1_2d, p2_2d)` tal que `(p2_2d - p1_2d).cross(centroid[child_vis] - p1_2d) >= 0.0`.
4. **Cálculo de `Hinge3D` en `build_folded_mesh_with_options`** (tras aplicar el re-grounding `inv(transforms[support_root])` y el desplazamiento vertical `z_lift = (0, 0, half_t)`):
   - Sea `u_2d = (p2_2d - p1_2d).normalized()` y `perp_2d = Vec2::new(-u_2d.y, u_2d.x)`.
   - `p1_3d = xf_parent.transform_point(Vec3::new(p1_2d.x, p1_2d.y, 0.0)) + z_lift`
   - `p2_3d = xf_parent.transform_point(Vec3::new(p2_2d.x, p2_2d.y, 0.0)) + z_lift`
   - `pivot_3d = (p1_3d + p2_3d) * 0.5`
   - `axis_3d = xf_parent.transform_dir(Vec3::new(u_2d.x, u_2d.y, 0.0)).normalized()`
   - `ref_zero_dir_3d = xf_parent.transform_dir(Vec3::new(perp_2d.x, perp_2d.y, 0.0)).normalized()`
   - `child_dir_3d = xf_child.transform_dir(Vec3::new(perp_2d.x, perp_2d.y, 0.0)).normalized()`
   - Verificación garantizada: $\vec{a} \cdot \vec{r}_0 = 0$, $\vec{a} \cdot \vec{c} = 0$, y $R(\vec{a}, \theta)\,\vec{r}_0 = \vec{c}$ a precisión de máquina (`< 1e-6`).

### 1.5 Corrección Crítica: Bug del Doblez Fantasma cuando `Apoyo != BASE`

![Bug reproducido: Apoyo cambiado y Doblado manual en BASE generando +63° fantasma](C:/Users/dvdin/.gemini/antigravity/brain/d8e9c1f6-52a9-494e-bd92-10528e710616/fig4_bug_apoyo_doblez_fantasma.jpg)

> [!CAUTION]
> **Causa raíz que debe evitar la app paralela:** En la captura superior el usuario asignó `Apoyo` a una pared lateral distinta de `BASE` y luego pulsó `Doblado manual` → `BASE`. Aunque la pista de `BASE` marcaba **`0°`**, el panel apareció doblado a **`+63°`**.
> ¿Por qué ocurría?
> 1. La bisagra entre `Apoyo` (cara `2`) y `BASE` (cara `0 = fold_root`) tiene `canonical_face_id = 2`, por lo que `keyframe_tracks` contenía `face_id = 2` a `0°`.
> 2. Sin embargo, `manual_faces` / `fold_order` contenía `BASE` (`fid = 0`). Al no encontrar `fid = 0` en `keyframe_tracks`, `compute_current_face_angles` caía al cálculo por defecto del slider (`0.70 * 90° = 63°`) en `raw_angles[0]`.
> 3. Finalmente, el bloque de transferencia de `raw_angles[fold_root]` veía `raw_angles[2] == 0°` y lo **sobreescribía con `63°`**.

**Solución obligatoria en `compute_current_face_angles`:**
1. Definir `let has_keyframe_tracks = !opts.keyframe_tracks.is_empty();`.
2. Si `has_keyframe_tracks`, `explicit_on_root` solo es `true` si `opts.keyframe_tracks.iter().any(|t| t.face_id == fid)`.
3. Tras evaluar `opts.keyframe_tracks`, si `has_keyframe_tracks` y `fid` **no** tiene pista explícita: asignar `raw_angles[fid] = base_angle_map[fid]; continue;` (jamás calcular un ángulo por slider ni `fold_order`).
4. En el bloque de transferencia de `raw_angles[fold_root]` hacia `cur`, comprobar `let cur_has_track = opts.keyframe_tracks.iter().any(|t| t.face_id == cur) || opts.fold_tracks.iter().any(|t| t.face_id == cur);` y solo transferir si `!cur_has_track`.

### 1.6 Exportación GLB / Blender (`export_animated_glb`)
- Incluir `opts.keyframe_tracks.is_empty()` en `is_untouched_flat` y `!eff_opts.keyframe_tracks.is_empty()` en `max_progress = 2.0`.
- Cuando `!eff_opts.keyframe_tracks.is_empty()`, muestrear **60 pasos lineales** (`map_u(u) = u` sin `smoothstep` global) para respetar las proporciones exactas de los fotogramas clave solapados del usuario al abrir el `.glb` o `.blend`.

---

## 2. Gizmo 3D de Rotación sobre el Eje Estilo Blender (`src/viewport_3d.rs`)

![Gizmo 3D circular estilo Blender anclado sobre el eje de hendido y barra Undo](C:/Users/dvdin/.gemini/antigravity/brain/d8e9c1f6-52a9-494e-bd92-10528e710616/fig2_gizmo_eje_y_undo_3d.jpg)

### 2.1 Posicionamiento y Tamaño Constante en Pantalla
- El gizmo **siempre** se centra en `h.pivot_3d` (punto medio del hendido 3D) y su plano es **perpendicular a `h.axis_3d`**, nunca sobre el área del panel.
- Base ortonormal en el plano del aro:
  - $\vec{u}_0 = \text{h.ref\_zero\_dir\_3d}$ (dirección `0°`).
  - $\vec{u}_1 = (\text{h.axis\_3d} \times \vec{u}_0).\text{normalized()}$ (dirección `+90°`).
  - Cualquier ángulo $\phi$ sobre el aro 3D es:
    $$P(\phi) = \text{pivot\_3d} + (\vec{u}_0 \cos\phi + \vec{u}_1 \sin\phi) \cdot R_{\text{world}}$$
- **Tamaño constante en pantalla:**
  - `radius_px = (rect.width().min(rect.height()) * 0.155).clamp(48.0, 72.0)`
  - `world_per_px`: en perspectiva `depth_z / focal`, en ortogonal `cam.distance / focal`, donde `focal = rect.min_side * 1.15`.
  - `radius_world = radius_px * world_per_px`.

### 2.2 Capas Visuales del Gizmo (`draw_hinge_rotation_gizmo`)
1. **Línea del Eje ("El Eje"):**
   - Extensión semitransparente ámbar (`#fbbf24`, alpha 125) más allá de `p1_3d..p2_3d` en `±0.55 * radius_world`.
   - Cresta física del hendido `p1_3d..p2_3d` con halo suave (`5.5 px`, alpha 65) + núcleo nítido (`2.6 px`, `#f59e0b`) + puntos en extremos + cubo central (`4.4 px` con borde blanco).
2. **Sector Angular Barrido (`0° → θ`):**
   - Malla abanico de 28 triángulos proyectados desde `pivot_3d` al arco `[0, theta_rad]`, translúcida: cian (`#38bdf8`) para positivo, naranja (`#f97316`) para negativo, amarillo (`#facc15`) durante el arrastre activo.
3. **Aro 3D completo (72 segmentos) con profundidad:**
   - Para cada segmento comprobar `radial.dot((eye - pivot_3d).normalized()) >= -0.12`: arco frontal grueso y brillante (`2.4 / 3.1 / 3.6 px`), arco trasero atenuado (`1.35 px`, alpha 95).
4. **Marcas de Transportador cada `15°`:**
   - Ticks proyectados en 3D desde `0.91*R` a `1.0*R` (`0.84*R` y más gruesos en múltiplos de `45°`: `0°, ±45°, ±90°, ±135°, 180°`).
5. **Radios y Tirador Interactivo:**
   - Radio de referencia `0°` (`pivot_2d → P(0)`).
   - Indicador corto en el plano del panel móvil (`pivot_2d → pivot_3d + child_dir_3d * 0.42 * R`).
   - Radio activo (`pivot_2d → P(θ)`) + perilla circular (`6.6 / 7.8 / 8.5 px` con borde blanco) + dos flechas tangenciales curvas en `θ ± 0.14..0.30 rad`.
6. **Etiqueta Flotante de Grados:**
   - Píldora oscura con borde del color activo (`13.0 pt`): en reposo `Eje #1 · +90°`; al arrastrar `Eje #1 (A3) · +24.4° · F35`.

### 2.3 Interacción Dual sin Singularidades (`interact_hinge_rotation_gizmo`)
> [!IMPORTANT]
> **Orden de ejecución obligatorio en el frame:** Evaluar hover y drag del Gizmo **ANTES** de la órbita de cámara (`Left Drag`) y del picking de caras. Si `over_fold_gizmo || dragging_fold_gizmo || over_corner_gizmo`, bloquear órbita y picking.

- **Hit-test del gizmo (`pointer_hits_hinge_gizmo`):** distancia $\le 14\text{ px}$ a la perilla `handle_2d`, $\le 7.5\text{ px}$ al radio activo, o $\le 10.5\text{ px}$ a cualquiera de los 72 segmentos del aro.
- **Unproyección exacta (`Camera3D::screen_ray`):**
  - Perspectiva: `ro = eye`, `rd = (forward + right*(dx/focal) + up*(dy/focal)).normalized()`.
  - Ortogonal: `scale = focal / distance`, `ro = eye + right*(dx/scale) + up*(dy/scale)`, `rd = forward`.
- **Modo 1 — Rueda 3D Planar (`|rd · axis_3d| >= 0.24`):**
  - Intersectar rayo `(ro, rd)` con plano `(X - pivot_3d)·axis_3d = 0` → `hit`, `v = hit - pivot_3d`, `phi = atan2(v·u1, v·u0)`.
  - Usar incremento envuelto más corto `d_phi = wrap_pi(now_phi - prev_phi)` sumado a `accum_angle_deg` (clamp `[-180°, +180°]`). Esto permite agarrar cualquier punto del aro 360° con **salto cero**.
- **Modo 2 — Fallback Tangencial de Canto (`|rd · axis_3d| < 0.24`):**
  - Cuando la cámara mira el aro casi de perfil (eje horizontal en pantalla), calcular `screen_tangent` proyectando el vector tangente 3D `u1*cos(phi_grab) - u0*sin(phi_grab)` en el punto del aro más cercano al clic inicial, y avanzar `d_rad = dm.dot(screen_tangent) / ring_radius_px`. Así subir el ratón levanta la solapa sin saltos de 180°.
- **Snapping (`snap_gizmo_angle`):**
  - Si `fold_step_5deg || ctrl`: múltiplos exactos de `5°`.
  - Si `!shift`: imán suave `±1.75°` hacia `[-180, -135, -90, -45, 0, 45, 90, 135, 180]`.
  - Si `shift`: resolución libre de `0.1°`.
- **Picking 3D dual (Ejes + Áreas):**
  - En modo `Orden de doblado` / `Doblado manual` / `Doblado negativo`, primero comprobar si el puntero está a $\le 11.5\text{ px}$ de algún segmento de `mesh_3d.hinges_3d` (el más cercano a cámara gana); si no, hacer picking del triángulo frontal y resolver su `Hinge3D` por `child_face_id`. Al pasar el ratón se ilumina en cian el eje objetivo antes del clic.
  - Incluso tras salir del modo de selección, hacer clic en una cara que ya tiene pista de doblado cambia el gizmo directamente a su eje.

---

## 3. Barra de Controles 3D, Botón `90°`, Dope Sheet Multipista y Tipografía (`src/viewport_3d.rs`)

### 3.1 Botón `90°` y Corrección de Glifos y Layout

![Botones de la barra 3D donde se incorporó el botón 90° junto a +5°](C:/Users/dvdin/.gemini/antigravity/brain/d8e9c1f6-52a9-494e-bd92-10528e710616/fig1_barra_3d_boton_90.png)

![Dope Sheet multipista con claves y problema previo de selección/borrado y glifo cuadrado](C:/Users/dvdin/.gemini/antigravity/brain/d8e9c1f6-52a9-494e-bd92-10528e710616/fig3_dope_sheet_claves.png)

![Comparativa de tipografía pequeña en barras inferiores 3D antes de ampliarla](C:/Users/dvdin/.gemini/antigravity/brain/d8e9c1f6-52a9-494e-bd92-10528e710616/fig5_tipografia_barra_3d.png)

Cambios exactos en la interfaz inferior del visor 3D:
1. **Botón `90°` de un clic:**
   - **Barra general `Montaje` (cuando no hay pistas de doblez):** orden de botones `[-5°] [slider] [+5°] [90°] [5°] [DragValue °]`. Al pulsar `90°`: `*fold_animating = false; *fold_progress = 1.0;` (se resalta en azul `#0284c7` cuando está en `90°`).
   - **Barra del doblez activo (`Eje #n`):** orden de botones `[Eje #n Label] [-5°] [slider] [+5°] [90°] [DragValue °] [±Inv] [0° aquí] [+Clave F..] [Borrar clave] [×]`. Al pulsar `90°`: emite `fold_edit_started = true` y `set_active_step_signed_angle = Some(90.0)`.
2. **Eliminación de glifo `◆` no soportado:**
   - La fuente integrada de `egui` no incluye `U+25C6` (`◆`) y renderizaba `□` (visible en Fig. 3). Se sustituyeron todos los textos de botones por etiquetas ASCII/UTF-8 nativas: `0° aquí`, `+Clave F..` / `Clave F..`, `Borrar clave` / `Borrar (N)`, `×`. Los rombos visuales en el Dope Sheet sí se dibujan geométricamente como polígonos vectoriales (`Shape::convex_polygon` de 4 vértices).
3. **Ampliación tipográfica y holgura sin recortes (Fig. 5):**
   - `step_bar_height`: `44.0 px` (antes `38.0`), botones de `28.0 px` de alto, fuente `12.0–13.0 pt`, `right_w = 526.0` (evita cualquier recorte del botón rojo `×`).
   - **Dope Sheet:** `ruler_h = 24.0 px`, `row_h = 28.0 px` (hasta 4 pistas visibles antes de scroll), `label_col_w = 164.0 px`, cabecera `DOBLECES / CLAVES` en `11.5 pt`, números de regla en `12.0 pt`, etiquetas de pista `#1 BASE 0°` en `13.0 pt`, etiquetas de rombo seleccionado/hover `F35 +90°` en `11.5 pt`, y radios de rombo aumentados a `5.4 / 6.4 / 7.2 px`.
   - **Barra inferior de transporte (`master_bar_height = 44.0 px`):** `Fotograma` / `Montaje` en `13.0 pt`, botones y `DragValue` en `12.5–13.0 pt`, `right_controls_w = 182.0` (con pistas) / `218.0` (sin pistas).
   - **Ayuda al pie del lienzo 3D:** `12.5 pt` con color claro `#cbd5e1` (alpha `232`).

### 3.2 Selección, Arrastre y Borrado de Fotogramas Clave en el Dope Sheet
- Pasar `selected_keyframes: &[(usize, usize)]` (pares `(step_idx, kf_idx)`) a `show_3d_viewport`.
- **Visualización:**
  - Rombo seleccionado: relleno naranja `#f97316`, borde blanco `1.8 px`, radio `7.2 px` + etiqueta flotante `F{frame} {±deg}°`.
  - Tramos con cambio de ángulo (`|k1.angle - k0.angle| > 0.1`): barra redondeada coloreada (azul positivo, naranja negativo) que permite ver de un vistazo cuándo **dos dobleces se solapan en el tiempo**.
- **Interacciones sobre el Dope Sheet (`TimelineDrag`):**
  - **Clic izquierdo en rombo:** selecciona la pista + selecciona el rombo (`Shift` o `Ctrl` alterna multiselección) y al soltar sin arrastrar salta el playhead a `kf.t`.
  - **Arrastrar rombo horizontalmente:** desplaza `kf.t` ajustado a fotogramas enteros (acotado entre el rombo anterior y el siguiente) y actualiza el playhead en vivo.
  - **Arrastrar la barra de color entre rombos (`ShiftTrack`):** desplaza **todos** los fotogramas clave de esa pista a la vez para solapar dobleces en medio segundo.
  - **Clic / arrastre en regla o fondo vacío:** mueve la aguja de fotograma y limpia `selected_keyframes`.
  - **Borrado de claves (3 vías):**
    1. Botón **`Borrar clave`** (o `Borrar (N)` si hay multiselección; activo si `!selected_keyframes.is_empty() || on_kf`).
    2. Tecla **`Supr` (`Delete`) o `Retroceso` (`Backspace`)** cuando hay claves seleccionadas.
    3. **Clic derecho directo sobre cualquier rombo** → borra inmediatamente esa clave (`delete_specific_keyframe = Some((step_idx, kf_idx))`).

---

## 4. Zoom 3D con la Tecla `Z` Dirigido al Puntero del Ratón (`viewport_3d.rs` + `app.rs`)

### 4.1 Algoritmo `Camera3D::zoom_at_screen_pos`
Guardar `last_viewport_rect: Option<Rect>` en `Camera3D` en cada frame de `show_3d_viewport`.
Al pulsar `Z` (`factor = 1.0 / 1.55`) o `Shift+Z` (`factor = 1.55`) con el puntero sobre el visor 3D o en `ViewMode::Mode3D`:

1. Lanzar el rayo 3D `(ro, rd)` desde `screen_ray(pointer_pos, rect, ...)`.
2. **Determinar el punto de anclaje `anchor_3d`:**
   - **Prioridad 1:** Intersección exacta rayo–triángulo (**Möller–Trumbore**) contra todos los triángulos de `mesh.tris`, quedándose con el menor `t > 1.0`.
   - **Prioridad 2 (vacío):** Intersección del rayo con el plano suelo `Z = 0` si `|rd.z| > 0.08` y `1.0 < t < old_dist * 3.5`.
   - **Prioridad 3 (horizonte):** Intersección con el plano focal perpendicular a `forward` que pasa por `self.target`.
3. **Escalado invariante bajo el puntero (funciona en Perspectiva y Ortogonal):**
   ```rust
   let old_dist = self.distance.max(20.0);
   let new_dist = (old_dist * factor).clamp(25.0, 9000.0);
   let k = new_dist / old_dist;
   self.target = anchor_3d + (self.target - anchor_3d) * k;
   self.distance = new_dist;
   ```
   **Propiedad matemática:** $\vec{p}_{\text{anchor}} - \vec{e}_{\text{new}} = k\,(\vec{p}_{\text{anchor}} - \vec{e}_{\text{old}})$. El punto 3D exacto bajo el ratón **no se mueve de píxel en pantalla** mientras la cámara se acerca a esa zona y desplaza progresivamente el pivote de órbita `self.target` hacia ella.

---

## 5. Estado de Aplicación, Regla "Cero Animaciones Inventadas" e Historial `Undo`/`Redo` 3D (`src/app.rs`)

### 5.1 Estructuras de Estado

```rust
#[derive(Debug, Clone)]
pub struct FoldTrack {
    pub pt: Vec2,                 // Punto interior en la cara móvil (para etiqueta y fallback)
    pub hinge_pt: Option<Vec2>,   // Punto medio 2D de la bisagra (invariante al cambiar Apoyo)
    pub keyframes: Vec<fold_3d::FoldKeyframe>,
    pub awaiting_initial_angle: bool,
}

#[derive(Debug, Clone)]
pub struct FoldStateSnapshot {
    pub support_face_pt: Option<Vec2>,
    pub fold_order_pts: Vec<Vec2>,
    pub negative_fold_pts: Vec<Vec2>,
    pub manual_fold_enabled: bool,
    pub manual_fold_pts: Vec<Vec2>,
    pub base_fold_angles_pts: Vec<(Vec2, f64)>,
    pub fold_tracks: Vec<FoldTrack>,
    pub fold_max_caps_pts: Vec<(Vec2, f64)>,
    pub selected_fold_track: Option<usize>,
    pub selected_keyframes: Vec<(usize, usize)>,
    pub animation_cleared: bool,
    pub fold_progress: f64,
}
```
Añadir en `CadApp`:
- `pub fold_total_frames: u32` (por defecto `100`, rango `20..=600`).
- `pub selected_keyframes: Vec<(usize, usize)>`.
- `pub fold_undo_stack: Vec<FoldStateSnapshot>` (máx. 100 instantáneas).
- `pub fold_redo_stack: Vec<FoldStateSnapshot>`.
- En cualquier transformación global 2D (`xform` al rotar/voltear el troquel), transformar tanto `tr.pt = xform(tr.pt)` como `tr.hinge_pt`.

### 5.2 Regla "Nada se Anima si el Usuario no lo ha Establecido"
- **Eliminar** cualquier función tipo `recompute_fold_track_timings()` que reescriba tiempos secuenciales `i/n .. (i+1)/n` al añadir o borrar dobleces.
- **No forzar nunca** `self.fold_progress = 2.0` al seleccionar, rotar o añadir dobleces.
- Al activar `Orden de doblado` o `Doblado manual`: si `fold_tracks.is_empty()`, fijar `animation_cleared = true`, `fold_animating = false`, `fold_auto_finish = false`, `fold_progress = 0.0`.
- Al pinchar un área/eje nuevo (`add_or_select_fold_step_by_link`):
  - **No mover el playhead** (`cur_t` se mantiene donde esté).
  - Crear la pista con **un único fotograma clave** `[FoldKeyframe { t: cur_t, angle_deg: frozen_start_deg }]` (estático en `0°`, sin inventar `F35` ni segundo rombo).
- Al girar con el gizmo, slider o botón `90°` (`apply_active_step_signed_angle`):
  - Hacer `tr.upsert_keyframe(cur_t, clamped_deg, frame_eps)` exclusivamente en el fotograma actual `cur_t`.
  - Si el usuario quiere animar: deja `F0 = 0°`, mueve la aguja a `F40` y gira a `90°` → se crean únicamente las claves `F0` y `F40`. Para solapar el Doblez #2 antes de `F40`, mueve la aguja a `F15`, pincha el segundo eje (`F15 = 0°`), mueve a `F60` y gira a `90°`.

### 5.3 Historial `Undo` / `Redo` 3D (Solución a Foto 2)
- Contexto 3D:
  ```rust
  fn is_3d_undo_context(&self) -> bool {
      self.view_mode == ViewMode::Mode3D
          || self.tool == Tool::View3D
          || self.fold_pick_mode != FoldPickMode::None
          || self.picking_support
          || self.mouse_over_3d
  }
  ```
- **Habilitación de botones superiores (`Undo` / `Redo`):**
  - `Undo` activo si `self.doc.can_undo() || !self.artwork_undo.is_empty() || !self.fold_undo_stack.is_empty()`.
  - `Redo` activo si `self.doc.can_redo() || !self.fold_redo_stack.is_empty()`.
- **Prioridad al pulsar `Undo` / `Ctrl+Z` (y análogo en `Redo` / `Ctrl+Y` / `Ctrl+Shift+Z`):**
  1. Si está en `Tool::Texture` y `!artwork_undo.is_empty()` → `undo_artwork`.
  2. Si `is_3d_undo_context() && !fold_undo_stack.is_empty()` → `undo_fold()`.
  3. Si `doc.undo()` → deshacer CAD 2D.
  4. Respaldo si `doc` no tenía nada que deshacer pero `!fold_undo_stack.is_empty()` → `undo_fold()`.
- **Un único snapshot por gesto continuo:**
  - `Viewport3DResult::fold_edit_started` se activa **solo en el primer frame de movimiento real** de un arrastre de gizmo (`HingeGizmoDrag::pushed_undo`), slider (`drag_started()`), arrastre de rombo o arrastre de barra (`TimelineDrag::*::pushed_undo`), y en clics discretos (`-5°`, `+5°`, `90°`).
  - Todas las acciones discretas (`add_or_select_fold_step_by_link` al añadir, `stamp_keyframe_on_selected`, `delete_keyframes_list`, `invert_active_step_sign`, `delete_active_step`, `set_support_face_by_id`, `NegativeFold`, `Reset animación`, `RESET TOTAL`, `Animación automática`) llaman a `self.push_fold_undo()` antes de mutar.
- **Borrado seguro de claves (`delete_keyframes_list`):**
  - Ordenar los pares `(step_idx, kf_idx)` de mayor a menor antes de eliminar para no invalidar índices; si una pista se queda con `0` claves, eliminar también la pista completa y limpiar `fold_order_pts` / `manual_fold_pts`.
- **Atajos de teclado 3D:**
  - `K` (en cualquier vista con pistas) o `I` (solo cuando `mouse_over_3d` para no chocar con `Tool::Intersect` en 2D): fijar fotograma clave en el fotograma actual.
  - `Delete` / `Backspace` (cuando `!selected_keyframes.is_empty()`): borrar los fotogramas clave seleccionados.
  - `Z` / `Shift+Z` (cuando `mouse_over_3d || view_mode == Mode3D`): zoom dirigido al puntero.

---

## 6. Pruebas Unitarias de Verificación para Reproducir en la App Paralela

Implementar y verificar estas 4 pruebas unitarias para garantizar paridad matemática y ausencia de regresiones:

1. **`test_hinge_3d_axis_pivot_on_crease_not_area_and_apoyo_rerooting`** ([fold_3d.rs](file:///d:/MIS%20PROYECTOS/troqueles-vicente-2/src/fold_3d.rs#L3375)):
   - Cadena de 3 paneles (`Base — Wall — Lid`).
   - Verifica que `pivot_3d` cae **sobre la línea del hendido** (`y = 80`), nunca sobre el centroide del panel (`y = 105`), que la bisagra de `Lid` se eleva en 3D con `Wall` a `90°`, que $R(\text{axis\_3d}, \theta)\,\text{ref\_zero\_dir\_3d} \approx \text{child\_dir\_3d}$, y que cambiar `Apoyo` a `Lid` re-orienta `parent/child` manteniendo exactamente el mismo ángulo.
2. **`test_overlapping_multi_keyframes_one_fold_starts_before_previous_finishes`** ([fold_3d.rs](file:///d:/MIS%20PROYECTOS/troqueles-vicente-2/src/fold_3d.rs#L3475)):
   - Solapa 3 pistas: Doblez 0 (`F0→F60: 0°→90°`), Doblez 1 (`F20→F80: 0°→-120°`, empieza antes de que termine el 0) y Doblez 2 de 3 claves (`F10→F50→F90: 0°→110°→90°`). Verifica interpolación exacta en `F20`, `F50` (los 3 simultáneos) y `F95`, más exportación `.glb` válida.
3. **`test_custom_apoyo_and_manual_base_pick_with_zero_keyframe_has_no_phantom_fold`** ([fold_3d.rs](file:///d:/MIS%20PROYECTOS/troqueles-vicente-2/src/fold_3d.rs#L3593)):
   - Reproduce exactamente Fig. 4 (`Apoyo = wall`, clic manual en `BASE` con clave `0°`) y verifica que para `prog ∈ {0.0, 0.70, 1.0, 2.0}` no aparece ningún doblez fantasma.
4. **`test_camera_3d_zoom_at_screen_pos_pins_pointer_target`** ([viewport_3d.rs](file:///d:/MIS%20PROYECTOS/troqueles-vicente-2/src/viewport_3d.rs#L2688)):
   - Verifica en perspectiva y ortogonal que `Camera3D::zoom_at_screen_pos` mantiene el punto 3D bajo el cursor a `< 1.0 px` del mismo píxel de pantalla y acerca `cam.target` hacia el punto señalado.
