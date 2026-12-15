"""Import Troqueles Vicente 2.0 animated GLB and create a self-contained Blender scene."""
import bpy
import sys
import math
from mathutils import Vector

source, destination = sys.argv[sys.argv.index('--') + 1:][:2]
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
scene.unit_settings.system = 'METRIC'
scene.unit_settings.scale_length = 1
scene.render.fps = 30
bpy.ops.import_scene.gltf(filepath=source, disable_bone_shape=True)

# Clean up any auxiliary glTF_not_exported collection/objects created by Blender's glTF importer
for col in list(bpy.data.collections):
    if 'glTF_not_exported' in col.name:
        for obj in list(col.objects):
            bpy.data.objects.remove(obj, do_unlink=True)
        bpy.data.collections.remove(col)

meshes = [o for o in scene.objects if o.type == 'MESH']
if not meshes:
    raise RuntimeError('El archivo no contiene geometria 3D.')

scene.frame_start = 0
scene.frame_end = 270
scene.timeline_markers.new('Plano abierto', frame=0)
scene.timeline_markers.new('Plegado completo', frame=120)
scene.timeline_markers.new('Comienza apertura', frame=150)
scene.timeline_markers.new('Plano abierto de nuevo', frame=270)

rigs = [o for o in scene.objects if o.type == 'ARMATURE']
if len(meshes) != 1 or len(rigs) != 1:
    raise RuntimeError(f'Se requiere 1 malla y 1 armadura (encontrados: {len(meshes)} mallas, {len(rigs)} armaduras)')
rig, troquel = rigs[0], meshes[0]
if troquel.data.shape_keys is not None:
    raise RuntimeError('No se permiten shape keys')

troquel.name = 'Troquel_Malla_Unica'
rig.name = 'Esqueleto_Plegado'
# Clean, unobtrusive stick display so bone pyramids do not obscure the folded box in the viewport
rig.data.display_type = 'STICK'
rig.show_in_front = False

# Enable Dual Quaternion skinning (Preserve Volume) on the Armature modifier so welded 50/50 fold
# hinges bend into smooth, continuous, unbroken cardboard corners without pinching or tearing!
for mod in troquel.modifiers:
    if mod.type == 'ARMATURE':
        mod.use_deform_preserve_volume = True

for act in bpy.data.actions:
    act.use_fake_user = True

cycle = next((a for a in bpy.data.actions if a.name.startswith('02_')), None)
if cycle is None and bpy.data.actions:
    cycle = bpy.data.actions[0]
if cycle is not None:
    if rig.animation_data is None:
        rig.animation_data_create()
    # Remove glTF-created NLA tracks so the active Action plays directly and keyframes show on the Timeline
    while len(rig.animation_data.nla_tracks) > 0:
        rig.animation_data.nla_tracks.remove(rig.animation_data.nla_tracks[0])
    rig.animation_data.use_nla = False
    rig.animation_data.action = cycle
    # Blender 4.4 / 5.x (including 5.3+) slotted actions support
    if hasattr(rig.animation_data, 'action_slot') and getattr(cycle, 'slots', None):
        if len(cycle.slots) > 0:
            slot = next((s for s in cycle.slots if getattr(s, 'target_id_type', '') == 'OBJECT'), cycle.slots[0])
            rig.animation_data.action_slot = slot

# Bound every animation sample so the camera frames both the flat and folded box cleanly.
points = []
for frame in range(0, 271, 6):
    scene.frame_set(frame)
    bpy.context.view_layer.update()
    for obj in meshes:
        points.extend(obj.matrix_world @ Vector(corner) for corner in obj.bound_box)
scene.frame_set(0)

slots = list(troquel.data.materials)
def category(mat):
    name = mat.name if mat else ''
    if 'Exterior' in name:
        return 0
    if 'Interior' in name:
        return 1
    return 2

indices = [category(slots[p.material_index]) for p in troquel.data.polygons]
materials = []
for index, name in enumerate(['Exterior', 'Interior', 'Espesor']):
    material = (
        next((m for m in slots if m and 'Canto_Corrugado' in m.name), None)
        if index == 2
        else None
    )
    material = material or next((m for m in slots if category(m) == index), None)
    if material is None:
        material = bpy.data.materials.new(name)
        material.diffuse_color = (0.55, 0.36, 0.17, 1.0)
    materials.append(material)

for material in materials:
    material.use_fake_user = True
troquel.data.materials.clear()
for material, name in zip(materials, ['Exterior', 'Interior', 'Espesor']):
    material.name = name
    troquel.data.materials.append(material)
for poly, index in zip(troquel.data.polygons, indices):
    poly.material_index = index
    # Smooth shading on continuous exterior/interior cardboard skins; crisp flat shading on cut edges
    poly.use_smooth = (index != 2)

# Supply a white fallback for material preview spheres while keeping vertex AO colors on geometry.
color_layer = troquel.data.color_attributes.get('Color')
if color_layer:
    for datum in color_layer.data:
        c = datum.color
        if max(c[0], c[1], c[2]) < 0.001:
            datum.color = (0.001, 0.001, 0.001, c[3])

for material in materials:
    if not material.use_nodes or material.node_tree is None:
        continue
    nodes = material.node_tree.nodes
    links = material.node_tree.links
    for vertex in [
        n for n in nodes
        if n.type in {'VERTEX_COLOR', 'ATTRIBUTE'}
        and (n.type != 'ATTRIBUTE' or n.attribute_name == 'Color')
    ]:
        outgoing = list(vertex.outputs['Color'].links)
        if not outgoing:
            continue
        luminance = nodes.new('ShaderNodeRGBToBW')
        threshold = nodes.new('ShaderNodeMath')
        threshold.operation = 'GREATER_THAN'
        threshold.inputs[1].default_value = 0.0001
        # Blender 5.x uses ShaderNodeMix (RGBA); older Blender supports ShaderNodeMixRGB
        try:
            fallback = nodes.new('ShaderNodeMix')
            fallback.data_type = 'RGBA'
            fallback.blend_type = 'MIX'
            fallback.inputs['A'].default_value = (1.0, 1.0, 1.0, 1.0)
            links.new(vertex.outputs['Color'], luminance.inputs[0])
            links.new(luminance.outputs[0], threshold.inputs[0])
            links.new(threshold.outputs[0], fallback.inputs['Factor'])
            links.new(vertex.outputs['Color'], fallback.inputs['B'])
            out_socket = fallback.outputs['Result']
        except Exception:
            fallback = nodes.new('ShaderNodeMixRGB')
            fallback.blend_type = 'MIX'
            fallback.inputs[1].default_value = (1.0, 1.0, 1.0, 1.0)
            links.new(vertex.outputs['Color'], luminance.inputs[0])
            links.new(luminance.outputs[0], threshold.inputs[0])
            links.new(threshold.outputs[0], fallback.inputs[0])
            links.new(vertex.outputs['Color'], fallback.inputs[2])
            out_socket = fallback.outputs[0]
        for link in outgoing:
            target = link.to_socket
            links.remove(link)
            links.new(out_socket, target)

# Keep imported exterior artwork & corrugated UVs intact as the active render UV map.
if troquel.data.uv_layers:
    original_uv_name = troquel.data.uv_layers.active.name
    troquel.data.uv_layers[original_uv_name].active = True
    troquel.data.uv_layers[original_uv_name].active_render = True

low = Vector(tuple(min(p[i] for p in points) for i in range(3)))
high = Vector(tuple(max(p[i] for p in points) for i in range(3)))
center = (low + high) / 2.0
span = max(max(high - low), 0.1)

bpy.ops.object.camera_add(location=center + Vector((1.2, -1.5, 1.2)) * span)
camera = bpy.context.object
camera.name = 'Camara_Plegado'
camera.rotation_euler = (center - camera.location).to_track_quat('-Z', 'Y').to_euler()
camera.data.type = 'ORTHO'
camera.data.ortho_scale = span * 1.9
camera.data.clip_start = 0.001
camera.data.clip_end = max(100.0, span * 20.0)
scene.camera = camera

for name, offset, power, size in [
    ('Principal', (1.0, -1.0, 2.0), 350.0, 1.5),
    ('Relleno', (-1.0, -0.5, 1.0), 180.0, 1.3),
    ('Contraluz', (0.0, 1.0, 1.5), 250.0, 1.0),
]:
    bpy.ops.object.light_add(type='AREA', location=center + Vector(offset) * span)
    light = bpy.context.object
    light.name = name
    light.data.energy = power * span * span
    light.data.shape = 'DISK'
    light.data.size = size * span
    light.rotation_euler = (center - light.location).to_track_quat('-Z', 'Y').to_euler()

bpy.ops.mesh.primitive_plane_add(size=span * 8.0, location=(center.x, center.y, low.z - 0.002))
floor = bpy.context.object
floor.name = 'Suelo_estudio'
floor_mat = bpy.data.materials.new('Fondo_gris_claro')
floor_mat.diffuse_color = (0.28, 0.32, 0.38, 1.0)
floor.data.materials.append(floor_mat)

scene.world = bpy.data.worlds.new('Ambiente_estudio')
scene.world.use_nodes = True
if 'Background' in scene.world.node_tree.nodes:
    scene.world.node_tree.nodes['Background'].inputs[0].default_value = (0.45, 0.5, 0.6, 1.0)
    scene.world.node_tree.nodes['Background'].inputs[1].default_value = 0.4

scene.render.engine = 'CYCLES'
scene.cycles.samples = 32
scene.render.resolution_x = 1600
scene.render.resolution_y = 1200
scene.render.resolution_percentage = 100

# Leave timeline at frame 120 (final folded position) and select the Armature so keyframes
# are immediately visible on the Timeline and Spacebar plays the full animation!
bpy.ops.object.select_all(action='DESELECT')
rig.select_set(True)
bpy.context.view_layer.objects.active = rig
scene.frame_set(120)
bpy.context.view_layer.update()
for screen in bpy.data.screens:
    for area in screen.areas:
        if area.type == 'VIEW_3D':
            area.spaces.active.region_3d.view_perspective = 'CAMERA'

scene['Instrucciones'] = (
    'Espacio: reproducir. Fotogramas 0-120: plegado; 120-150: pausa; '
    '150-270: apertura. Unidades: metros.'
)
bpy.ops.file.pack_all()
bpy.ops.wm.save_as_mainfile(filepath=destination)
print('BLEND_CREATED=' + destination)
