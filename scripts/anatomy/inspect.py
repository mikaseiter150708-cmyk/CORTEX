# List the objects of an anatomy FBX (names, polygon counts, bounds) — headless Blender.
import bpy, sys, json
src = sys.argv[sys.argv.index("--") + 1]
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.fbx(filepath=src)
out = []
for o in bpy.context.scene.objects:
    if o.type != "MESH" or len(o.data.vertices) == 0:
        continue
    bb = [o.matrix_world @ v.co for v in o.data.vertices] if len(o.data.vertices) < 1 else None
    mn = [min((o.matrix_world @ v.co)[a] for v in o.data.vertices) for a in range(3)]
    mx = [max((o.matrix_world @ v.co)[a] for v in o.data.vertices) for a in range(3)]
    out.append({"name": o.name, "polys": len(o.data.polygons), "min": [round(x, 3) for x in mn], "max": [round(x, 3) for x in mx]})
print("JSON" + json.dumps(out))
