# Anatomy asset build (spec 16 §2.2): headless, reproducible.
#   Blender -b --factory-startup -P scripts/anatomy/build.py -- <nervous.fbx> <out dir> [--spine <skeletal.fbx>]
#     [--preview out.png]
# Input: Z-Anatomy NervousSystem100.fbx and SkeletalSystem100.fbx (CC BY-SA 4.0). Kept: the brain, the
# spinal cord in the vertebral column and only the nerves that go into the brain — cranial nerves and the
# spinal nerve roots — not the nerves of the whole body (owner, 2026-12-03). Output in <out dir>:
#   anatomy.json            regions (key, name, kind, group, side), LOD table, sample sets, transform
#   tissue_lod1.bin         LOD1 tissue mesh: float32 xyz · int8 normal xyz + uint8 cavity · uint16 region
#                           · uint32 indices (≤ 300k triangles, 16 §2.4)
#   samples.bin             particle slots: float32 xyz · int8 normal xyz + uint8 depth · uint16 region,
#                           area-weighted on the cortex (notes, "Mind" layer) and on cord + nerves (originals)
# Coordinates: engine is y-up, the brain centred at the origin, 1 unit = 1/18 m (brain ≈ 3.2 units long);
# anterior points to −x so the default lateral view shows the left hemisphere with the face to the left.
import bpy
import bmesh
import json
import os
import re
import struct
import sys
import hashlib
import random

import numpy as np

argv = sys.argv[sys.argv.index("--") + 1 :]
SRC, OUT = argv[0], argv[1]
PREVIEW = argv[argv.index("--preview") + 1] if "--preview" in argv else None
SPINE = argv[argv.index("--spine") + 1] if "--spine" in argv else None
os.makedirs(OUT, exist_ok=True)
random.seed(0xC0C7E)
rng = np.random.default_rng(0xC0C7E)

SCALE = 18.0

SKIP = re.compile(
    r"dura|falx|tentorium|meninges|arachnoid|eyeball|eye|sclera|cornea|iris|pupil|lens|retina|vitreous|zonular|"
    r"lacrimal|nasolacrimal|cochlea|vestibule\b|semicircular|ampulla|bony limb|tympanic|middle ear|external ear|"
    r"internal ear|auditory tube|\bear\b|ventricle|aqueduct|central canal|choroid plexus|ependyma|optic axis|"
    r"septum pellucidum|suspensory|ciliary|accessory visual|dilator|sphincter|folds of iris|spiral canal|"
    r"interpeduncular fossa|^brain$|^cerebrum$|^cerebral hemisphere$|^telencephalon$|nervous system$|"
    r"^brainstem$|^diencephalon$|^grey matter$|^white matter$|lobe$|^cranial nerves$|^spinal nerves$|^ganglia$",
    re.I,
)
CEREBELLUM = re.compile(
    r"cerebell|biventral|semilunar|gracile lobule|quadrangular|culmen|declive|folium|tuber of vermis|pyramis|"
    r"uvula|nodule of vermis|lingula of cerebellum|flocculus|central lobule|tonsil", re.I,
)
BRAINSTEM = re.compile(
    r"pons|midbrain|medulla oblongata|tegmentum|tectum|colliculus|olive|pyramid of medulla|peduncle|"
    r"cuneate tubercle|gracile tubercle|trigeminal tubercle|retro-olivary|anterolateral sulcus|posterolateral sulcus|"
    r"median fissure of medulla|median sulcus of medulla|lateral funiculus of medulla|basilar part", re.I,
)
CORD = re.compile(r"^spinal cord$|^white matter of spinal cord$|cauda equina", re.I)
DEEP = re.compile(
    r"nucleus|nuclei|thalam|putamen|pallidus|striatum|hippocamp|amygdal|claustrum|corpus callosum|fornix|"
    r"commissur|capsule|white matter|grey matter|habenula|mamillary|geniculate|septal|stria |basal forebrain|"
    r"reticular|tract|fasciculus|funiculus|horn of spinal|intermediate|central structures|central mesencephalic|"
    r"red nucleus|oculomotor complex|spinal reticular|projection fibres|commissural fibres|optic chiasm|"
    r"lateral intermediate|walls of", re.I,
)
NERVE = re.compile(
    r"nerve|plexus|ganglia|ganglion|trunk|rami|branch|cord of brachial|roots|sympathetic|chorda tympani|"
    r"division of", re.I,
)
SPINAL_ROOT = re.compile(r"root of spinal nerve|roots of nerves|spinal ganglion", re.I)
CRANIAL = re.compile(
    r"\((i|ii|iii|iv|v|vi|vii|viii|ix|x|xi|xii)\)|cranial|olfactory|optic|oculomotor|trochlear|trigeminal|abducens|"
    r"facial|vestibul|cochlear|glossopharyngeal|vagus|accessory nerve|hypoglossal|mandibular|maxillary|ophthalmic|"
    r"alveolar|lingual nerve|buccal|mental nerve|chorda|mylohyoid|meningeal",
    re.I,
)
VERTEBRA = re.compile(r"^(atlas \(c1\)|axis \(c2\)|vertebra [ctl]\d+|sacrum|coccyx)$", re.I)
CORTEX = re.compile(r"gyr|sulc|pole|lobule|cuneus|insula|operculum|lat_fis|temporal plane|olfactory sulcus", re.I)


def base_name(n):
    return re.sub(r"\.(l|r|j)$", "", n).strip()


def side_of(n):
    m = re.search(r"\.(l|r)$", n)
    return m.group(1) if m else "m"


def classify(n):
    b = base_name(n)
    if SKIP.search(b):
        return None
    if CEREBELLUM.search(b):
        return "cerebellum"
    if CORD.search(b):
        return "cord"
    if BRAINSTEM.search(b):
        return "brainstem"
    if NERVE.search(b) and not re.search(r"nucleus|tract", b, re.I):
        # only the nerves that go into the brain: the cranial nerves and the spinal nerve roots at the
        # cord; plexus, limb, chest nerves and the sympathetic trunk stay out (owner, 2026-12-03)
        keep = CRANIAL.search(b) or SPINAL_ROOT.search(b)
        return "nerve" if keep and not re.search(r"plexus|intercostal|sympathetic", b, re.I) else None
    if DEEP.search(b):
        return "deep"
    if CORTEX.search(b):
        return "cortex"
    return "deep"


# LOD1 triangle budget per group (sum ≤ 300k, 16 §2.4); deep structures stay out of LOD1 (they are
# inside the hemispheres and appear with the section plane in phase 6)
BUDGET = {"cortex": 170_000, "cerebellum": 34_000, "brainstem": 14_000, "cord": 8_000, "nerve": 40_000, "spine": 50_000}
# particle slots per group
SAMPLES = {"cortex": 90_000, "cerebellum": 12_000, "brainstem": 4_000, "cord": 40_000, "nerve": 40_000, "spine": 40_000}

def import_all():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.fbx(filepath=SRC)
    if SPINE is not None:
        before = set(bpy.data.objects)
        bpy.ops.import_scene.fbx(filepath=SPINE)
        # from the skeleton only the vertebral column
        for o in set(bpy.data.objects) - before:
            if o.type == "MESH" and not VERTEBRA.search(base_name(o.name)):
                bpy.data.objects.remove(o, do_unlink=True)
            elif o.type == "MESH":
                o["cx_spine"] = 1


import_all()
# atlas annotation leaders are single triangles; real parts have many faces
meshes = [o for o in bpy.context.scene.objects if o.type == "MESH" and len(o.data.polygons) >= 12]
meshes.sort(key=lambda o: o.name)

groups = {}
for o in meshes:
    g = "spine" if o.get("cx_spine") == 1 else classify(o.name)
    if g is None:
        continue
    groups.setdefault(g, []).append(o)

# frame: centre of the cerebrum (cortex parts), engine axes
cx = np.concatenate([np.array([o.matrix_world @ v.co for v in o.data.vertices]) for o in groups["cortex"]])
centre = (cx.min(0) + cx.max(0)) / 2


def to_engine(p):
    # blender: x left-right, y posterior(+)/anterior(−), z up → engine: x = y (anterior −x), y = z, z = x
    q = (p - centre) * SCALE
    return np.stack([q[:, 1], q[:, 2], q[:, 0]], axis=1)


regions = []
region_index = {}


def region_for(o, g):
    return region_for_name(o.name, g)


def region_for_name(name, g):
    key = re.sub(r"[^a-z0-9]+", "_", base_name(name).lower()).strip("_")
    s = side_of(name)
    k = f"{key}_{s}" if s in ("l", "r") else key
    if k not in region_index:
        region_index[k] = len(regions)
        kind = {"cortex": "cortex_region", "cerebellum": "cortex_region", "brainstem": "deep_structure",
                "deep": "deep_structure", "cord": "spinal_segment", "nerve": "nerve", "spine": "deep_structure"}[g]
        regions.append({"key": k, "name": base_name(name), "side": s, "group": g, "kind": kind})
    return region_index[k]


def tri_mesh(o):
    """Triangulated copy of an object's evaluated mesh as numpy arrays (world → engine)."""
    bm = bmesh.new()
    bm.from_mesh(o.data)
    bmesh.ops.triangulate(bm, faces=bm.faces[:])
    bm.verts.ensure_lookup_table()
    v = np.array([o.matrix_world @ x.co for x in bm.verts], dtype=np.float64)
    f = np.array([[x.index for x in face.verts] for face in bm.faces], dtype=np.int64)
    bm.free()
    return to_engine(v), f


def decimate(o, ratio):
    if ratio >= 0.999:
        return
    if o.data.users > 1:
        o.data = o.data.copy()  # mirrored halves share data; each side is reduced on its own
    m = o.modifiers.new("lod", "DECIMATE")
    m.ratio = max(0.02, ratio)
    m.use_collapse_triangulate = True
    bpy.context.view_layer.objects.active = o
    for x in bpy.context.selected_objects:
        x.select_set(False)
    o.select_set(True)
    bpy.ops.object.modifier_apply(modifier="lod")


def vertex_normals(v, f):
    n = np.zeros_like(v)
    fn = np.cross(v[f[:, 1]] - v[f[:, 0]], v[f[:, 2]] - v[f[:, 0]])
    for k in range(3):
        np.add.at(n, f[:, k], fn)
    ln = np.linalg.norm(n, axis=1, keepdims=True)
    return n / np.maximum(ln, 1e-12)


def cavity(v, n, f):
    """Cavity per vertex (0 = deep in a sulcus, 1 = crest): normals of neighbours tilting inwards."""
    acc = np.zeros(len(v))
    cnt = np.zeros(len(v))
    for a, b in ((0, 1), (1, 2), (2, 0)):
        i, j = f[:, a], f[:, b]
        d = v[j] - v[i]
        dl = np.linalg.norm(d, axis=1) + 1e-12
        # convex edge: neighbour normal tilts away from the edge direction
        c = np.einsum("ij,ij->i", n[j] - n[i], d) / dl
        np.add.at(acc, i, c)
        np.add.at(acc, j, c)
        np.add.at(cnt, i, 1)
        np.add.at(cnt, j, 1)
    k = acc / np.maximum(cnt, 1)
    # smooth over the one-ring twice: a sulcus is a band, not single dark vertices
    for _ in range(2):
        s = np.zeros_like(k)
        c2 = np.zeros_like(k)
        for a, b in ((0, 1), (1, 2), (2, 0)):
            np.add.at(s, f[:, a], k[f[:, b]])
            np.add.at(c2, f[:, a], 1)
        k = 0.5 * k + 0.5 * s / np.maximum(c2, 1)
    lo, hi = np.percentile(k, 3), np.percentile(k, 97)
    return np.clip((k - lo) / max(hi - lo, 1e-9), 0, 1)


# ---------- LOD1 tissue ----------
out_v, out_n, out_c, out_r, out_f = [], [], [], [], []
group_tris = {}
offset = 0
for g, objs in groups.items():
    if g not in BUDGET:
        continue
    total = sum(sum(len(p.vertices) - 2 for p in o.data.polygons) for o in objs)  # triangles after split
    ratio = BUDGET[g] / max(total, 1)
    tris = 0
    for o in objs:
        decimate(o, ratio)
        v, f = tri_mesh(o)
        if len(f) == 0:
            continue
        # decimating thin tubes can leave stretched slivers (straight lines across the body): drop
        # triangles with an edge far longer than the part's typical edge
        e = np.stack([np.linalg.norm(v[f[:, a]] - v[f[:, b]], axis=1) for a, b in ((0, 1), (1, 2), (2, 0))], 1)
        f = f[e.max(1) <= 8 * np.median(e) + 1e-9]
        if len(f) == 0:
            continue
        n = vertex_normals(v, f)
        r = region_for(o, g)
        out_v.append(v)
        out_n.append(n)
        out_c.append(cavity(v, n, f))
        out_r.append(np.full(len(v), r, dtype=np.uint16))
        out_f.append(f + offset)
        offset += len(v)
        tris += len(f)
    group_tris[g] = tris

V = np.concatenate(out_v).astype(np.float32)
N = np.concatenate(out_n)
C = np.concatenate(out_c)
R = np.concatenate(out_r)
F = np.concatenate(out_f).astype(np.uint32)
nrm8 = np.clip(np.round(N * 127), -127, 127).astype(np.int8)
cav8 = np.clip(np.round(C * 255), 0, 255).astype(np.uint8)
with open(os.path.join(OUT, "tissue_lod1.bin"), "wb") as fh:
    fh.write(V.tobytes())
    packed = np.zeros((len(V), 4), dtype=np.uint8)
    packed[:, :3] = nrm8.view(np.uint8)
    packed[:, 3] = cav8
    fh.write(packed.tobytes())
    fh.write(R.astype("<u2").tobytes())
    if (len(R) * 2) % 4:
        fh.write(b"\0\0")
    fh.write(F.astype("<u4").tobytes())

# ---------- particle slots (area-weighted, from the full-resolution source) ----------
group_names = {g: [o.name for o in objs] for g, objs in groups.items()}
groups = None
import_all()
meshes = {o.name: o for o in bpy.context.scene.objects if o.type == "MESH" and len(o.data.polygons) > 0}
sv, sn, sd, sr, sets = [], [], [], [], []
start = 0
for g in ("cortex", "cerebellum", "brainstem", "cord", "nerve", "spine"):
    tri_v, tri_r = [], []
    for name in group_names[g]:
        src = meshes.get(name)
        if src is None:
            continue
        v, f = tri_mesh(src)
        tri_v.append(v[f])
        tri_r.append(np.full(len(f), region_for_name(name, g), dtype=np.uint16))
    T = np.concatenate(tri_v)
    TR = np.concatenate(tri_r)
    area = np.linalg.norm(np.cross(T[:, 1] - T[:, 0], T[:, 2] - T[:, 0]), axis=1) / 2
    k = SAMPLES[g]
    pick = rng.choice(len(T), size=k, p=area / area.sum())
    u = rng.random(k)
    w = rng.random(k)
    flip = u + w > 1
    u[flip], w[flip] = 1 - u[flip], 1 - w[flip]
    P = T[pick, 0] + u[:, None] * (T[pick, 1] - T[pick, 0]) + w[:, None] * (T[pick, 2] - T[pick, 0])
    Nn = np.cross(T[pick, 1] - T[pick, 0], T[pick, 2] - T[pick, 0])
    Nn /= np.maximum(np.linalg.norm(Nn, axis=1, keepdims=True), 1e-12)
    # depth along the body for the cord/nerves (0 at the brain, 1 at the feet): order of the stream
    depth = np.clip((P[:, 1].max() - P[:, 1]) / max(np.ptp(P[:, 1]), 1e-9), 0, 1)
    sv.append(P.astype(np.float32))
    sn.append(Nn)
    sd.append(depth)
    sr.append(TR[pick])
    sets.append({"group": g, "start": start, "count": k})
    start += k
SV = np.concatenate(sv)
SN = np.clip(np.round(np.concatenate(sn) * 127), -127, 127).astype(np.int8)
SD = np.clip(np.round(np.concatenate(sd) * 255), 0, 255).astype(np.uint8)
SR = np.concatenate(sr)
with open(os.path.join(OUT, "samples.bin"), "wb") as fh:
    fh.write(SV.tobytes())
    packed = np.zeros((len(SV), 4), dtype=np.uint8)
    packed[:, :3] = SN.view(np.uint8)
    packed[:, 3] = SD
    fh.write(packed.tobytes())
    fh.write(SR.astype("<u2").tobytes())

# the start view frames brain and spine; the nerves to hands and feet reach beyond it
core_groups = {"cortex", "cerebellum", "brainstem", "cord", "spine"}
core_r = np.array([regions[int(r)]["group"] in core_groups for r in R])
CV = V[core_r] if core_r.any() else V
core_bounds = {"min": CV.min(0).tolist(), "max": CV.max(0).tolist()}
bmin = V.min(0).tolist()
bmax = V.max(0).tolist()
cortex_rows = [r for r in regions if r["group"] == "cortex"]
meta = {
    "source": [
        {"file": os.path.basename(f), "sha256": hashlib.sha256(open(f, "rb").read()).hexdigest()}
        for f in ([SRC] + ([SPINE] if SPINE else []))
    ],
    "units": f"1 unit = {1 / SCALE:.4f} m",
    "axes": "y up, anterior -x, left hemisphere +z",
    "bounds": {"min": bmin, "max": bmax},
    "coreBounds": core_bounds,
    "lod1": {"vertices": int(len(V)), "triangles": int(len(F)), "groups": group_tris},
    "samples": {"count": int(len(SV)), "sets": sets},
    "regions": regions,
    "cortexRegions": len(cortex_rows),
}
with open(os.path.join(OUT, "anatomy.json"), "w") as fh:
    json.dump(meta, fh, indent=1, sort_keys=True)
print("BUILT", json.dumps({"vertices": len(V), "triangles": len(F), "groups": group_tris, "regions": len(regions), "samples": len(SV)}))

if PREVIEW:
    # quick look: the LOD1 mesh in workbench, lateral view
    bpy.ops.wm.read_factory_settings(use_empty=True)
    me = bpy.data.meshes.new("lod1")
    pv = V[:, [2, 0, 1]] * np.array([1, 1, 1])  # back to a z-up frame for the preview camera
    me.from_pydata(pv.tolist(), [], F.reshape(-1, 3).tolist())
    ob = bpy.data.objects.new("lod1", me)
    bpy.context.scene.collection.objects.link(ob)
    cam = bpy.data.cameras.new("cam")
    co = bpy.data.objects.new("cam", cam)
    bpy.context.scene.collection.objects.link(co)
    co.location = (14, -2.5, -3)
    co.rotation_euler = (1.75, 0, 1.57)
    cam.lens = 35
    bpy.context.scene.camera = co
    sc = bpy.context.scene
    sc.render.engine = "BLENDER_WORKBENCH"
    sc.display.shading.light = "MATCAP"
    sc.render.resolution_x = 900
    sc.render.resolution_y = 1200
    sc.render.filepath = PREVIEW
    bpy.ops.render.render(write_still=True)
