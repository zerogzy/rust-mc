"""照 engine\\crates\\assets 的查找规则，静态检查全部方块和物品的模型、贴图。

用法：python -I 工具\\模型比对\\审查资源.py <names.txt> <输出目录>
names.txt 由 engine 的 world 测试 dump_names 生成（每行 "b 名字" / "i 名字"）。
只读 engine\\crates\\assets\\data\\*.bin 和 26.3 jar，不改任何东西。
"""
import io
import json
import os
import struct
import sys
import zipfile
from collections import Counter, defaultdict

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DATA = os.environ.get("AUDIT_DATA") or os.path.join(ROOT, "engine", "crates", "assets", "data")
TECH = os.environ.get("AUDIT_TECH")  # 换一份 tech.bin（试跑导出脚本的结果）
JAR = os.path.join(os.environ["USERPROFILE"], "horizon-tools", "minecraft-26.3", "versions", "26.3", "26.3.jar")
# 顺序和 assets/src/lib.rs 的 EXTRA 一样，后面的盖前面的
BINS = ["packs", "extra", "farm", "guns", "furniture", "backpack", "warborn", "food", "tech"]
MOD_OF = {"packs": "材质包", "extra": "动物/杂项", "farm": "农夫琐事2", "guns": "枪械", "furniture": "家具",
          "backpack": "背包", "warborn": "WarBorn", "food": "食物模组", "tech": "科技模组", "jar": "原版", "create": "机械动力"}
# 还没进引擎的包（比如 C 做好、等 A 接的 create.bin）：AUDIT_EXTRA=路径1;路径2，名字取文件名，叠在最后
EXTRA_BINS = {os.path.splitext(os.path.basename(x))[0]: x for x in os.environ.get("AUDIT_EXTRA", "").split(";") if x}
BINS = BINS + list(EXTRA_BINS)

names_file, out_dir = sys.argv[1], sys.argv[2]
os.makedirs(out_dir, exist_ok=True)

overlay = {}       # 名字 -> (bin, bytes)
collide = []       # (名字, 先前 bin, 后来 bin)
for b in BINS:
    d = open(EXTRA_BINS[b] if b in EXTRA_BINS else TECH if (b == "tech" and TECH) else os.path.join(DATA, b + ".bin"), "rb").read()
    n, = struct.unpack_from("<H", d, 0)
    at = 2
    for _ in range(n):
        k, = struct.unpack_from("<H", d, at); at += 2
        name = d[at:at + k].decode("utf-8"); at += k
        ln, = struct.unpack_from("<I", d, at); at += 4
        body = d[at:at + ln]; at += ln
        if name in overlay and overlay[name][0] != "packs" and overlay[name][1] != body:
            collide.append((name, overlay[name][0], b))
        overlay[name] = (b, body)

jar = zipfile.ZipFile(JAR)
jar_names = set(jar.namelist())


def read(path):
    """path 相对 assets/minecraft/；返回 (来源, bytes) 或 None。"""
    if path in overlay:
        return overlay[path]
    full = "assets/minecraft/" + path
    if full in jar_names:
        return ("jar", jar.read(full))
    return None


def strip(s):
    return s[len("minecraft:"):] if s.startswith("minecraft:") else s


def js(path):
    r = read(path)
    if r is None:
        return None, None
    try:
        return r[0], json.loads(r[1].decode("utf-8-sig"))
    except Exception:
        return r[0], "BAD"


model_cache = {}


def model(n):
    if n not in model_cache:
        model_cache[n] = js(f"models/{n}.json")
    return model_cache[n]


def chain(n):
    out, seen = [], set()
    while n and n not in seen and len(out) < 32 and not n.startswith("builtin/"):
        seen.add(n)
        src, m = model(n)
        if not isinstance(m, dict):
            out.append((n, None))
            break
        out.append((n, m))
        n = strip(m["parent"]) if isinstance(m.get("parent"), str) else None
    return out


def resolve(n, key):
    c = chain(n)
    for _ in range(16):
        t = next((m["textures"][key] for _, m in c if m and isinstance(m.get("textures"), dict) and key in m["textures"]), None)
        if t is None:
            return None
        if isinstance(t, dict):
            t = t.get("sprite", "")
        t = strip(t)
        if t.startswith("#"):
            key = t[1:]
        else:
            return t
    return None


tex_cache = {}


def texinfo(t):
    """贴图 -> (来源, 宽, 高, 是否有动画 mcmeta) 或 None。"""
    if t in tex_cache:
        return tex_cache[t]
    file = t.split("#")[0].split("|")[0]
    r = read(f"textures/{file}.png")
    info = None
    if r is not None and r[1][:8] == b"\x89PNG\r\n\x1a\n":
        w, h = struct.unpack(">II", r[1][16:24])
        info = (r[0], w, h, read(f"textures/{file}.png.mcmeta") is not None)
    elif r is not None:
        info = (r[0], -1, -1, False)
    tex_cache[t] = info
    return info


def generated(n):
    return any(m and m.get("parent") and strip(m["parent"]) == "builtin/generated" for _, m in chain(n))


problems = defaultdict(list)  # 类别 -> [(来源, 对象, 说明)]
used_tex = {}                 # 贴图 -> 第一个用到它的模型


def check_model(n, who, src):
    """查一个模型；返回 (面数, 丢掉的面数)。"""
    c = chain(n)
    if not c:
        return 0, 0
    if c[-1][1] is None:
        miss = c[-1][0]
        problems["模型文件缺失"].append((src, who, f"{n}" + (f" 的父模型 {miss}" if miss != n else "")))
        return 0, 0
    for name, m in c:
        if "loader" in m:
            problems["模型用了引擎不认的 loader"].append((src, who, f"{name}: {m['loader']}"))
        if "render_type" in m:
            pass  # 坑清单已列，这里不重复
    if generated(n):
        k = 0
        while (t := resolve(n, f"layer{k}")) is not None:
            if texinfo(t) is None:
                problems["贴图文件缺失"].append((src, who, f"{n} layer{k} → {t}"))
            else:
                used_tex.setdefault(t, n)
            k += 1
        if k == 0:
            problems["平面物品没有 layer0"].append((src, who, n))
        return k, 0
    elems = next((m["elements"] for _, m in c if isinstance(m.get("elements"), list)), None)
    quads = next((m["quads"] for _, m in c if isinstance(m.get("quads"), list)), None)
    if elems is None and quads is None:
        problems["模型没有任何几何（elements/quads 都没有）"].append((src, who, n))
        return 0, 0
    total = dropped = 0
    bad = Counter()
    for e in elems or []:
        if e.get("shade") is False:
            problems["元素带 shade:false（引擎不读，会多一层明暗）"].append((src, who, n))
        for d, f in (e.get("faces") or {}).items():
            total += 1
            key = str(f.get("texture", "")).lstrip("#")
            t = resolve(n, key)
            if t is None:
                dropped += 1; bad[f"贴图键 #{key} 没定义"] += 1
            elif texinfo(t) is None:
                dropped += 1; bad[f"贴图文件缺失 {t}"] += 1
            else:
                used_tex.setdefault(t, n)
    for q in quads or []:
        total += 1
        t = str(q.get("t", ""))
        t = resolve(n, t[1:]) if t.startswith("#") else strip(t)
        if t is None:
            dropped += 1; bad[f"OBJ 贴图键 {q.get('t')} 没定义"] += 1
        elif texinfo(t) is None:
            dropped += 1; bad[f"贴图文件缺失 {t}"] += 1
        else:
            used_tex.setdefault(t, n)
    for why, k in bad.items():
        cat = "面被丢掉：" + ("贴图文件缺失" if "文件缺失" in why else "贴图键没定义")
        problems[cat].append((src, who, f"{n}：{why} ×{k}/{total}"))
    if total == 0:
        problems["模型没有任何几何（elements/quads 都没有）"].append((src, who, n))
    return total, dropped


def models_in_states(v, out):
    if isinstance(v, dict):
        for k, x in v.items():
            if k == "model" and isinstance(x, str):
                out.add(strip(x))
            else:
                models_in_states(x, out)
    elif isinstance(v, list):
        for x in v:
            models_in_states(x, out)


def models_in_item(v, out, bases):
    if isinstance(v, dict):
        t = strip(str(v.get("type", "")))
        if t == "model" and isinstance(v.get("model"), str):
            out.add(strip(v["model"]))
        if t == "special" and isinstance(v.get("base"), str):
            bases.add(strip(v["base"]))
        for x in v.values():
            models_in_item(x, out, bases)
    elif isinstance(v, list):
        for x in v:
            models_in_item(x, out, bases)


blocks, items = [], []
for line in open(names_file, encoding="utf-8"):
    k, _, n = line.strip().partition(" ")
    (blocks if k == "b" else items).append(n)

block_src = {}
for b in blocks:
    src, st = js(f"blockstates/{b}.json")
    block_src[b] = MOD_OF.get(src, "?") if src else "?"
    if st is None:
        problems["方块没有 blockstates 文件（走引擎特殊画法或看不见）"].append(("?", b, ""))
        continue
    if st == "BAD":
        problems["blockstates 解析失败"].append((MOD_OF[src], b, ""))
        continue
    ms = set()
    models_in_states(st, ms)
    for m in sorted(ms):
        check_model(m, "方块 " + b, MOD_OF[src])

for i in items:
    src, v = js(f"items/{i}.json")
    if v is None:
        problems["物品没有 items 定义文件"].append((block_src.get(i, "?"), i, ""))
        continue
    if v == "BAD":
        problems["items 定义解析失败"].append((MOD_OF[src], i, ""))
        continue
    ms, bases = set(), set()
    models_in_item(v.get("model"), ms, bases)
    if not ms and not bases:
        problems["物品定义里找不到模型"].append((MOD_OF[src], i, json.dumps(v)[:120]))
    for m in sorted(ms):
        check_model(m, "物品 " + i, MOD_OF[src])

# 贴图本身
for t, n in used_tex.items():
    src, w, h, anim = texinfo(t)
    s = MOD_OF.get(src, src)
    if w < 0:
        problems["贴图不是 PNG / 读不出尺寸"].append((s, t, n))
        continue
    if anim and w != 16:
        problems["动画贴图不是 16 宽（引擎只放第一帧，不会动）"].append((s, t, f"{w}×{h}"))
    elif w > 64 or (not anim and h > 64):
        problems["贴图大于 64（引擎隔点缩小，会糊/丢细线）"].append((s, t, f"{w}×{h}"))
    if not anim and w != h and t.startswith("block/"):
        problems["方块贴图不是正方形且没 mcmeta（可能是没登记的动画条）"].append((s, t, f"{w}×{h}"))

for name, a, b in collide:
    problems["叠加包同名文件互相覆盖（模组命名空间被压平）"].append((f"{MOD_OF[a]}→{MOD_OF[b]}", name, ""))

# 写报告
order = sorted(problems, key=lambda k: -len(problems[k]))
with open(os.path.join(out_dir, "静态检查.txt"), "w", encoding="utf-8") as f:
    f.write(f"方块 {len(blocks)}，物品 {len(items)}，用到贴图 {len(used_tex)}\n\n")
    for k in order:
        rows = problems[k]
        by = Counter(r[0] for r in rows)
        f.write(f"## {k}：{len(rows)} 条（" + "，".join(f"{a} {c}" for a, c in by.most_common()) + "）\n")
        for r in sorted(set(rows)):
            f.write(f"  [{r[0]}] {r[1]}  {r[2]}\n")
        f.write("\n")
for k in order:
    by = Counter(r[0] for r in problems[k])
    print(f"{len(problems[k]):5d}  {k}  (" + "，".join(f"{a} {c}" for a, c in by.most_common(6)) + ")")
