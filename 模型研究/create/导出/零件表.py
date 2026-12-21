# C2：零件 / 贴图位移 / 连接贴图汇总 → 产出\create_parts.json。用法：python -I 零件表.py（先跑 导出.py）
# 名字规则和 导出.py 一样：create:xxx → create/xxx（模型、贴图都是）；minecraft 的不变（26.3 没有的在 create_mc/ 下）
import json, os, struct
os.chdir(os.path.dirname(os.path.abspath(__file__)))
REF = "../../参考数据"
inv = json.load(open(f"{REF}/inventory/inventory.json", encoding="utf-8"))
ct = json.load(open(f"{REF}/ct/ct.json", encoding="utf-8"))["blocks"]
names = {}
for l in open("../产出/名字对照.txt", encoding="utf-8"):
    p = l.split()
    if len(p) >= 2 and ":" in p[0]: names[p[0]] = p[1]
# 外观包里有哪些文件：用来确认每个名字真的在
b = open("../产出/assets/data/create.bin", "rb").read(); n = struct.unpack_from("<H", b)[0]; i = 2; have = set()
for _ in range(n):
    l = struct.unpack_from("<H", b, i)[0]; i += 2; k = b[i:i + l].decode(); i += l
    d = struct.unpack_from("<I", b, i)[0]; i += 4 + d; have.add(k)
def eng(ref):
    ns, p = ref.split(":", 1)
    return p if ns == "minecraft" else f"create/{p}"
def tex(ref):
    t = eng(ref)
    if ref.startswith("minecraft:") and f"textures/create_mc/{t}.png" in have: return f"create_mc/{t}"
    return t
miss = []
parts = {}
for k, v in sorted(inv["partials"].items()):
    if not k.startswith("create:"): continue
    m = eng(k)
    if f"models/{m}.json" not in have: miss.append("model " + m)
    parts[k] = {"model": m, "quads": v["quads"], "sprites": [tex(s) for s in v["sprites"]]}
shifts = {}
for k, v in sorted(inv["sprite_shifts"].items()):
    if not v["from"].startswith("create:"): continue
    o = {"from": tex(v["from"]), "to": tex(v["to"])}
    for t in (o["from"], o["to"]):
        if f"textures/{t}.png" not in have: miss.append("texture " + t)
    if v.get("ct_type"): o |= {"ct_type": v["ct_type"], "sheet": v["sheet"]}
    shifts[k] = o
cts = {}
for bid, v in sorted(ct.items()):
    if not bid.startswith("create:"): continue
    cts[names.get(bid, bid)] = [{"state": s["state"], "behaviour": s["behaviour"].split(".")[-1],
        "rules": {d: [{"quad_dir": r["quad_dir"], "from": tex(r["sprite"]), "to": tex(r["target"]), "ct_type": r["ct_type"], "sheet": r["sheet"]} for r in rs]
                  for d, rs in s["rules"].items()}} for s in v["states"]]
out = {"note": "零件模型名、贴图名都已换成 create.bin 里的名字。parts 的键 = 原版 PartialModel 名 = 参考数据\\ber 里零件名去掉“partial ”前缀后 @ 前面那段。"
               "sprite_shifts：渲染器里 shiftUV/换图用（键是原版 SpriteShiftEntry）。ct：每个方块每个状态的连接贴图规则（参考数据\\ct\\ct.json 有逐场景的标准答案）。",
       "parts": parts, "sprite_shifts": shifts, "ct": cts}
json.dump(out, open("../产出/create_parts.json", "w", encoding="utf-8"), ensure_ascii=False, indent=1)
print("零件", len(parts), "贴图位移", len(shifts), "连接贴图方块", len(cts), "名字不在外观包里", len(miss), miss[:10])
