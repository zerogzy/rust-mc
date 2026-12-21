# 由参考数据自动生成每个方块实体 / 实体 / 物品渲染器的清单和总覆盖表。用法：python -I 生成清单.py
# 输入：参考数据\inventory、ber、entity、item、scenario、ct、place；源码 C:\Users\12953\modwork\create（tag mc1.21.1-6.0.10）
# 输出：清单\方块实体\<类型>.md、清单\覆盖表.md
import glob, json, os, re
os.chdir(os.path.dirname(os.path.abspath(__file__)))
REF = os.path.abspath("../参考数据")
SRC = "C:/Users/12953/modwork/create/src/main/java"
OUT = "清单"
os.makedirs(f"{OUT}/方块实体", exist_ok=True)
inv = json.load(open(f"{REF}/inventory/inventory.json", encoding="utf-8"))
ber_index = json.load(open(f"{REF}/ber/_index.json", encoding="utf-8"))["summary"]

def src_path(cls):
    if not cls: return None
    p = f"{SRC}/{cls.split('$')[0].replace('.', '/')}.java"
    return p if os.path.exists(p) else None

def method(path, names):
    """取出某个方法的原文（按大括号配对）"""
    if not path: return None
    s = open(path, encoding="utf-8").read()
    for n in names:
        m = re.search(rf"\n([ \t]*)(?:@Override\s*\n\s*)?(?:public |protected |private )?(?:static )?[\w<>\[\], ?]+ {n}\s*\(", s)
        if not m: continue
        i = s.index("{", m.end())
        depth, j = 0, i
        while j < len(s):
            if s[j] == "{": depth += 1
            elif s[j] == "}":
                depth -= 1
                if depth == 0: break
            j += 1
        return s[m.start() + 1:j + 1]
    return None

def short(name): return name.split(" ", 1)[-1]

# 场景：哪个场景录了哪种方块
scen = {}
for fn in glob.glob(f"{REF}/scenario/*.json"):
    v = json.load(open(fn, encoding="utf-8"))
    for f in v["frames"][:1] + v["frames"][-1:]:
        for k, w in f["watch"].items(): scen.setdefault(w["block"], set()).add(v["name"])
        for e in f.get("entities", []): scen.setdefault(e["type"], set()).add(v["name"])

rows = []
for t, x in sorted(inv["block_entities"].items()):
    name = t.split(":")[1]
    r = x["renderer"]
    sm = ber_index.get(t, {})
    path = src_path(r)
    blocks = x["blocks"]
    sc = sorted(set().union(*[scen.get(b, set()) for b in blocks])) if blocks else []
    # 这个类型的参考帧里出现过的零件和“other”段
    parts, others, frames = {}, {}, 0
    fpath = f"{REF}/ber/{name}.json"
    if os.path.exists(fpath):
        v = json.load(open(fpath, encoding="utf-8"))
        for f in v["frames"]:
            frames += 1
            for p in f.get("parts", []):
                if p.get("kind") == "other":
                    k = ",".join(p["sprites"]); others[k] = others.get(k, 0) + 1
                else:
                    n = short(p["name"]); parts.setdefault(n, {"n": 0, "uv": False, "swap": False})
                    parts[n]["n"] += 1
                    parts[n]["uv"] |= "uv_shift_px_u" in p
                    parts[n]["swap"] |= "sprite_to" in p
    status = "无渲染器" if not r else ("默认数据就画" if sm.get("parts_ok") else "要数据才画")
    rows.append((t, r, status, sm, sc, blocks))
    with open(f"{OUT}/方块实体/{name}.md", "w", encoding="utf-8") as o:
        o.write(f"# {t}\n\n")
        o.write(f"- 方块：{', '.join(blocks)}\n")
        o.write(f"- 渲染器：`{r}`" + (f"（源码 `{path.replace(SRC + '/', '')}`）" if path else "") + "\n")
        o.write(f"- Flywheel 视觉：`{x['visualizer']}`（只当参考；照渲染器做，结果应该一样）\n" if x["visualizer"] else "")
        o.write(f"- 状态：**{status}**\n\n")
        o.write("## 标准答案\n")
        if os.path.exists(fpath):
            o.write(f"- `参考数据\\ber\\{name}.json`：{sm.get('frames', 0)} 帧（状态 × 转速 {{0, 32, -96}} × 时刻 {{(0,0), (13,0.5)}}），零件 {sm.get('parts_ok', 0)} 个全部拟合通过，"
                    f"other 顶点 {sm.get('other_vertices', 0)}，没方块实体的状态 / 出错 {sm.get('errors', 0)}\n")
        for s_ in sc: o.write(f"- `参考数据\\scenario\\{s_}.json`：真实运转逐刻录制\n")
        if not sc and status == "要数据才画": o.write("- **还没有场景录制**（默认数据下不画，要物品/流体/文字/结构才画）\n")
        o.write("\n## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）\n")
        if parts:
            o.write("| 零件 | 出现帧数 | UV 滚动 | 换贴图 |\n|---|---|---|---|\n")
            for n, p in sorted(parts.items()): o.write(f"| `{n}` | {p['n']} | {'是' if p['uv'] else ''} | {'是' if p['swap'] else ''} |\n")
        else: o.write("（默认数据下没画零件）\n")
        if others:
            o.write("\n## 不走零件的部分（物品、流体、文字等，按贴图名）\n")
            for k, n in others.items(): o.write(f"- {k}（{n} 段）\n")
        body = method(path, ["renderSafe", "render"])
        if body:
            o.write("\n## 原版渲染代码（照抄，名字也照抄）\n```java\n" + body + "\n```\n")
        o.write("\n## 接入时要勾的\n- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）\n- [ ] 贴图滚动 / 换图一致\n- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder\n"
                "- [ ] 引擎坑清单（research\\引擎坑清单.md）第 9–16 条\n")

with open(f"{OUT}/覆盖表.md", "w", encoding="utf-8") as o:
    o.write("# 机械动力方块实体渲染：覆盖表（生成清单.py 自动生成）\n\n")
    from collections import Counter
    c = Counter(r[2] for r in rows)
    o.write(f"共 {len(rows)} 种方块实体：" + "，".join(f"{k} {v}" for k, v in c.items()) + "。\n\n")
    o.write("| 类型 | 渲染器 | 状态 | 默认数据帧 / 零件 | 场景录制 |\n|---|---|---|---|---|\n")
    for t, r, st, sm, sc, _ in rows:
        o.write(f"| [{t}](方块实体/{t.split(':')[1]}.md) | {(r or '-').split('.')[-1]} | {st} | {sm.get('frames', '-')} / {sm.get('parts_ok', '-')} | {', '.join(sc)} |\n")
print("写好", len(rows), "份清单")
