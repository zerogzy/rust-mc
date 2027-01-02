# WarBorn Renewed 的素材 → mods/warbornrenewed 自带的资源和配方。
# 用法：python -I 导出.py <资源库\warborn\资源>（里面有 assets\warbornrenewed、assets\minecraft）
# - assets/：骨骼模型、动画、护甲贴图、物品图标、声音、文字；data/：配方（原模组没有配方，按用户定的方案写；换迷彩 = 护甲 + 染料）
# - src/resources.in：打包清单
# 模组作者 liko，保留所有权利：只自己用，发布前必须拿到授权或换掉。
import json, os, shutil, struct, sys
SRC = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.realpath(__file__)))
# 下文会清空旧资源，拒绝在脱离所属模组的副本里运行。
if os.path.basename(os.path.dirname(os.getcwd())) != "warbornrenewed" or not os.path.isfile("../Cargo.toml"):
    sys.exit("导出脚本不在 warbornrenewed 模组目录下")
MOD = ".."
NS = "warbornrenewed"
A = SRC + "/assets/warbornrenewed"
files = {}
def load(p): return json.load(open(p, encoding="utf8"))
def raw(p): return open(p, "rb").read()
def put(k, v): files[k] = v if isinstance(v, bytes) else json.dumps(v, separators=(",", ":"), ensure_ascii=False).encode()
T = load("护甲表.json")
ours = lambda n: n.replace("-", "_")

# ---- 骨骼模型、动画、护甲贴图 ----
for f in os.listdir(A + "/geo"):
    if f.endswith(".geo.json"):
        put("geo/" + f[:-9] + ".json", load(f"{A}/geo/{f}"))
for f in os.listdir(A + "/animations"):
    put("animations/" + f.replace(".animation.json", ".json"), load(f"{A}/animations/{f}"))
texs = {p["tex"] for p in T} | {f"reb-backpack-{v}" for v in ("desert", "emr", "green", "multicam", "white")} | {"binocol"}
for t in sorted(texs):
    put(f"textures/armor/{t}.png", raw(f"{A}/textures/{t}.png"))

# ---- 物品图标：照 models/item/<名字>.json 的 layer0（望远镜是 gui 那个视角的） ----
names = [p["name"] for p in T] + [f"reb-backpack-{v}" for v in ("desert", "emr", "green", "multicam", "white")] + ["binocular"]
missing = []
for n in names:
    m = load(f"{A}/models/item/{n}.json")
    layer = (m.get("perspectives", {}).get("gui") or m)["textures"]["layer0"].split(":")[-1]
    p = f"{A}/textures/{layer}.png"
    if not os.path.exists(p):
        missing.append((n, layer))
        continue
    put(f"textures/item/{ours(n)}.png", raw(p))
    put(f"models/item/{ours(n)}.json", {"parent": "item/generated", "textures": {"layer0": f"{NS}:item/{ours(n)}"}})
    put(f"items/{ours(n)}.json", {"model": {"type": "model", "model": f"{NS}:item/{ours(n)}"}})
# 望远镜拿在手里是立体的（GeoItemRenderer：模型挪到 (0.5, 0.51, 0.5)）：每块方块换算成原版物品模型的一个元素，
# 转动合成一个 Rz·Ry·Rx；物品定义照原版的望远镜按显示位置分，手里用立体的，别处用平面图标
def binocular(g):
    from math import radians, degrees, sin, cos, asin, atan2
    d = g["description"]
    ku, kv = 16 / d["texture_width"], 16 / d["texture_height"]
    mul = lambda a, b: [[sum(a[i][k] * b[k][j] for k in range(3)) for j in range(3)] for i in range(3)]
    at = lambda m, v: [sum(m[i][k] * v[k] for k in range(3)) for i in range(3)]
    def turn(r):
        # GeckoLib：x、y 取反，先 X 再 Y 再 Z
        x, y, z = -radians(r[0]), -radians(r[1]), radians(r[2])
        rx = [[1, 0, 0], [0, cos(x), -sin(x)], [0, sin(x), cos(x)]]
        ry = [[cos(y), 0, sin(y)], [0, 1, 0], [-sin(y), 0, cos(y)]]
        rz = [[cos(z), -sin(z), 0], [sin(z), cos(z), 0], [0, 0, 1]]
        return mul(rz, mul(ry, rx))
    flip = lambda v: [-v[0], v[1], v[2]]
    (bone,) = g["bones"]
    group, gp = turn(bone["rotation"]), flip(bone["pivot"])
    out = []
    for c in bone["cubes"]:
        about = flip(c["pivot"])
        o = [p + q for p, q in zip(at(group, [p - q for p, q in zip(about, gp)]), gp)]
        o = [o[0] + 8, o[1] + 8.16, o[2] + 8]
        lo = [-(c["origin"][0] + c["size"][0]), c["origin"][1], c["origin"][2]]
        lo = [p + q - r for p, q, r in zip(lo, o, about)]
        m = mul(group, turn(c["rotation"]))
        y = asin(max(-1, min(1, -m[2][0])))
        if abs(m[2][0]) < 0.999999:
            x, z = atan2(m[2][1], m[2][2]), atan2(m[1][0], m[0][0])
        else:
            x, z = 0.0, atan2(-m[0][1], m[1][1])
        faces = {}
        for n, f in c["uv"].items():
            (u, v), (du, dv) = f["uv"], f["uv_size"]
            q = [u * ku, v * kv, (u + du) * ku, (v + dv) * kv]
            faces[n] = {"uv": [q[2], q[3], q[0], q[1]] if n in ("up", "down") else q, "texture": "#0"}
        r5 = lambda v: [round(t, 5) for t in v]
        out.append({"from": r5(lo), "to": r5([p + q for p, q in zip(lo, c["size"])]), "faces": faces,
                    "rotation": {"origin": r5(o), "x": round(degrees(x), 5), "y": round(degrees(y), 5), "z": round(degrees(z), 5)}})
    return out
third = {"rotation": [0, -90, 55], "translation": [0, 4, 0.5], "scale": [0.85] * 3}
first = {"rotation": [0, -90, 25], "translation": [1.13, 3.2, 1.13], "scale": [0.68] * 3}
put("models/item/binocular_in_hand.json", {
    "textures": {"0": f"{NS}:armor/binocol", "particle": f"{NS}:item/binocular"},
    "elements": binocular(load(f"{A}/geo/item/binocular.geo.json")["minecraft:geometry"][0]),
    "display": {f"{p}_{h}hand": v for p, v in (("thirdperson", third), ("firstperson", first)) for h in ("right", "left")}})
put("items/binocular.json", {"model": {"type": "select", "property": "display_context",
    "cases": [{"when": ["gui", "ground", "fixed"], "model": {"type": "model", "model": f"{NS}:item/binocular"}}],
    "fallback": {"type": "model", "model": f"{NS}:item/binocular_in_hand"}}})
# 原版就缺图的：原版显示成紫黑格子（缺图贴图），这里给它们一张一样的 16×16 紫黑格
def missing_png():
    import zlib
    rows = b"".join(b"\0" + b"".join((b"\xf8\x00\xf8" if (x < 8) != (y < 8) else b"\x00\x00\x00") for x in range(16)) for y in range(16))
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 16, 16, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
for n, layer in missing:
    put(f"textures/item/{ours(n)}.png", missing_png())
    put(f"items/{ours(n)}.json", {"model": {"type": "model", "model": f"{NS}:item/{ours(n)}"}})
    put(f"models/item/{ours(n)}.json", {"parent": "item/generated", "textures": {"layer0": f"{NS}:item/{ours(n)}"}})

# ---- 声音 ----
snd = load(A + "/sounds.json")
ev = {}
for k, v in snd.items():
    out = []
    for s in v["sounds"]:
        f = s["name"].split(":")[-1]
        put(f"sounds/{f}.ogg", raw(f"{A}/sounds/{f}.ogg"))
        out.append({"name": f"{NS}:{f}", "volume": s.get("volume", 1.0), "pitch": s.get("pitch", 1.0)})
    ev[k] = {"subtitle": v["subtitle"], "sounds": out} if "subtitle" in v else {"sounds": out}
put("sounds.json", ev)

# ---- 文字（原版只有英文、俄文：中文我写） ----
en = {k: v for k, v in load(A + "/lang/en_us.json").items() if not k.startswith("_")}
ZH_ITEM = {
    "6b47": "6B47 头盔", "opscore": "Ops-Core FAST 头盔", "panama": "奔尼帽", "pastgt": "PASGT 头盔", "6b45": "6B45 防弹衣",
    "iotv": "IOTV 防弹背心", "warmor": "Warmor 三代防弹衣", "jpc": "Crye JPC 插板背心", "uwin": "UWIN 插板背心",
}
CAMO = {"atacsfg": "A-TACS FG", "desert": "沙漠", "emr": "EMR 数码", "green": "橄榄绿", "winteremr": "冬季 EMR", "black": "黑色", "mm14": "MM14",
        "multicam": "多地形", "white": "白色", "ucp": "UCP", "blue": "联合国蓝", "wood": "林地"}
zh = {}
for k, v in en.items():
    if not k.startswith("item.warbornrenewed."):
        continue
    n = k.split(".")[-1]
    fam, _, var = n.partition("-")
    if fam in ZH_ITEM and n not in ("opscore-fc-b2200-voevoda", "6b47-fc-b2200-sso"):
        if var == "standard" or var == "":
            zh[k] = ZH_ITEM[fam]
        else:
            zh[k] = f"{ZH_ITEM[fam]}（{CAMO[var]}）"
zh.update({
    "item.warbornrenewed.gpngv-nato-wood": "ECH 头盔 + GPNVG-18 夜视仪（林地）",
    "item.warbornrenewed.gpngv-nato-desert": "ECH 头盔 + GPNVG-18 夜视仪（沙漠）",
    "item.warbornrenewed.ratnik-10t-wood": "战士头盔 + 10T 夜视仪（林地）",
    "item.warbornrenewed.ratnik-10t-desert": "战士头盔 + 10T 夜视仪（沙漠）",
    "item.warbornrenewed.opscore-fc-b2200-voevoda": "Ops-Core 头盔 + FC-B2200 夜视仪（军阀）",
    "item.warbornrenewed.6b47-fc-b2200-sso": "6B47 头盔 + FC-B2200 夜视仪（特战）",
    "item.warbornrenewed.nato-wood-helmet": "北约头盔（林地）", "item.warbornrenewed.nato-wood-chestplate": "北约防弹衣（林地）",
    "item.warbornrenewed.nato-sand-helmet": "北约头盔（沙色）", "item.warbornrenewed.nato-sand-chestplate": "北约防弹衣（沙色）",
    "item.warbornrenewed.press-helmet": "记者头盔", "item.warbornrenewed.press-vest": "记者防弹背心",
    "item.warbornrenewed.arm_bandage": "手臂绷带", "item.warbornrenewed.leg_bandage": "腿部绷带", "item.warbornrenewed.binocular": "望远镜",
})
GH = {"desert": "沙漠", "jungle": "丛林", "winter": "雪地", "sosna": "松林", "autumn": "秋季"}
for v, c in GH.items():
    zh[f"item.warbornrenewed.ghillie-helmet-{v}"] = f"吉利服兜帽（{c}）"
    zh[f"item.warbornrenewed.ghillie-body-{v}"] = f"吉利服上衣（{c}）"
    zh[f"item.warbornrenewed.ghillie-legs-{v}"] = f"吉利服裤子（{c}）"
for v in ("desert", "emr", "green", "multicam", "white"):
    zh[f"item.warbornrenewed.reb-backpack-{v}"] = f"电子战背包（{CAMO[v]}）"
zh.update({
    "material.warbornrenewed.leather": "皮革", "material.warbornrenewed.kevlar": "凯夫拉", "material.warbornrenewed.ceramic": "陶瓷",
    "material.warbornrenewed.ar500_steel": "AR500 钢", "material.warbornrenewed.uhmwpe": "超高分子量聚乙烯（迪尼玛）",
    "material.warbornrenewed.composite": "复合材料", "material.warbornrenewed.titanium": "钛",
    "tooltip.warbornrenewed.material": "材料：%s", "tooltip.warbornrenewed.attributes": "属性",
    "tooltip.warbornrenewed.protection_class": "防护等级：NIJ %s 级", "tooltip.warbornrenewed.vision_capabilities": "视觉系统",
    "tooltip.warbornrenewed.vision.nvg": "夜视仪（NVG）", "tooltip.warbornrenewed.vision.thermal": "热成像",
    "tooltip.warbornrenewed.nvg.status": "夜视仪：%s", "tooltip.warbornrenewed.nvg.up": "翻起", "tooltip.warbornrenewed.nvg.down": "放下（开启）",
    "key.warbornrenewed.nvg_toggle": "开关夜视仪", "key.warbornrenewed.reb_backpack_toggle": "开关电子战背包", "key.categories.warbornrenewed": "WarBorn",
    "attribute.warbornrenewed.bullet_resistance": "防弹", "attribute.warbornrenewed.protection_class": "防护等级",
    "attribute.warbornrenewed.blast_damage_multiplier": "爆炸伤害倍率", "attribute.warbornrenewed.armor_movement_speed": "护甲移速",
    "itemGroup.warbornrenewed": "WarBorn", "itemGroup.warbornrenewed.armor": "WarBorn",
    "curios.identifier.arms": "手臂", "curios.identifier.legs": "腿部", "curios.identifier.ghillie_hood": "吉利服兜帽",
    "curios.identifier.ghillie_top": "吉利服上衣", "curios.identifier.ghillie_pants": "吉利服裤子",
    "tooltip.warbornrenewed.reb.status": "电子战：%s", "tooltip.warbornrenewed.reb.enabled": "开启", "tooltip.warbornrenewed.reb.disabled": "关闭",
    "tooltip.warbornrenewed.reb.radius": "干扰半径：%s 格",
    "subtitle.warbornrenewed.armor.body_equip": "护甲板扣上", "subtitle.warbornrenewed.armor.body_unequip": "护甲板卸下",
    "subtitle.warbornrenewed.armor.helmet_equip": "头盔戴好", "subtitle.warbornrenewed.armor.helmet_unequip": "头盔摘下",
    "subtitle.warbornrenewed.vision.nvg_enable": "夜视仪开启", "subtitle.warbornrenewed.vision.nvg_disable": "夜视仪关闭",
})
def key(k):
    return k.replace("-", "_") if k.startswith("item.") else k
keep = ("item.", "material.", "tooltip.", "key.", "attribute.warbornrenewed.", "curios.identifier.", "subtitle.", "protection_class.", "itemGroup.")
lang = {key(k): [zh.get(k, v), v] for k, v in en.items() if k.startswith(keep) and "pack_id" not in k and "wrbdrones" not in k}
put("lang/zh_cn.json", {k: v[0] for k, v in lang.items()})
put("lang/en_us.json", {k: v[1] for k, v in lang.items()})
lost = [k for k in en if k.startswith("item.") and k not in zh]
if lost: print("没写中文：", lost)

# ---- 配方（用户定的方案） ----
I = lambda *names: "|".join(names)
fam = lambda f: [ours(p["name"]) for p in T if ours(p["name"]).startswith(f + "_") and "fc_b2200" not in ours(p["name"])]
shaped = [
    # 装饰：奔尼帽 = 羊毛 + 线；吉利服 = 树叶 + 羊毛 + 线（树叶决定是哪一种）
    [3, ["#wool", "#wool", "#wool", "#wool", "string", "#wool"], "panama_green", 1, "equipment", "panama"],
    [3, ["paper", "paper", "paper", "", "string", ""], "arm_bandage", 1, "equipment", ""],
    [3, ["", "string", "", "paper", "paper", "paper"], "leg_bandage", 1, "equipment", ""],
    # 一级头盔：皮革 + 铁锭
    [3, ["leather", "iron_ingot", "leather", "leather", "", "leather"], "pastgt_green", 1, "equipment", "pastgt"],
    [3, ["iron_ingot", "leather", "iron_ingot", "leather", "", "leather"], "6b47_green", 1, "equipment", "6b47"],
    [3, ["leather", "leather", "leather", "iron_ingot", "", "iron_ingot"], "press_helmet", 1, "equipment", ""],
    # 二级：铁锭 ×5 + 线
    [3, ["iron_ingot", "iron_ingot", "iron_ingot", "iron_ingot", "string", "iron_ingot"], "opscore_standard", 1, "equipment", "opscore"],
    # 三级：铁锭 ×4 + 铁块
    [3, ["iron_ingot", "iron_block", "iron_ingot", "iron_ingot", "", "iron_ingot"], "nato_wood_helmet", 1, "equipment", "nato_helmet"],
    # 四级背心：皮革 + 砖
    [3, ["leather", "", "leather", "leather", "brick", "leather", "leather", "leather", "leather"], "iotv_green", 1, "equipment", "iotv"],
    [3, ["brick", "", "brick", "leather", "brick", "leather", "leather", "leather", "leather"], "nato_wood_chestplate", 1, "equipment", "nato_chest"],
    [3, ["leather", "", "leather", "brick", "leather", "brick", "leather", "leather", "leather"], "press_vest", 1, "equipment", ""],
    # JPC：铁块 ×2 + 皮革
    [3, ["leather", "", "leather", "iron_block", "leather", "iron_block", "leather", "leather", "leather"], "jpc", 1, "equipment", "jpc"],
    # 五级：砖 + 铁块
    [3, ["brick", "", "brick", "brick", "iron_block", "brick", "brick", "brick", "brick"], "uwin", 1, "equipment", "uwin"],
    # 6B45：铁锭 + 钻石 ×2
    [3, ["iron_ingot", "", "iron_ingot", "diamond", "iron_ingot", "diamond", "iron_ingot", "iron_ingot", "iron_ingot"], "6b45_wood", 1, "equipment", "6b45"],
    # Warmor：钻石 ×3 + 铁块
    [3, ["diamond", "", "diamond", "iron_ingot", "iron_block", "iron_ingot", "iron_ingot", "diamond", "iron_ingot"], "warmor_green", 1, "equipment", "warmor"],
    # 望远镜、电子战背包（方案里没有，我补的）
    [3, ["glass", "", "glass", "iron_ingot", "iron_ingot", "iron_ingot"], "binocular", 1, "equipment", ""],
    [3, ["iron_ingot", "redstone", "iron_ingot", "leather", "copper_ingot", "leather", "leather", "leather", "leather"], "reb_backpack_green", 1, "equipment", "reb"],
]
LEAVES = {"desert": "acacia_leaves", "jungle": "jungle_leaves", "winter": "birch_leaves", "sosna": "spruce_leaves", "autumn": "dark_oak_leaves"}
for v, l in LEAVES.items():
    shaped += [
        [3, [l, l, l, l, "string", l], f"ghillie_helmet_{v}", 1, "equipment", "ghillie_helmet"],
        [3, [l, "string", l, l, "#wool", l, l, l, l], f"ghillie_body_{v}", 1, "equipment", "ghillie_body"],
        [3, [l, "#wool", l, l, "string", l, l, "", l], f"ghillie_legs_{v}", 1, "equipment", "ghillie_legs"],
    ]
# 夜视仪 = 头盔 + 玻璃 ×2 + 红石 + 金锭（无序）；哪种头盔出哪种夜视仪
nvg = lambda helmet, out: [[helmet, "glass", "glass", "redstone", "gold_ingot"], out, 1, "equipment", "nvg"]
loose = [
    nvg("nato_wood_helmet", "gpngv_nato_wood"), nvg("nato_sand_helmet", "gpngv_nato_desert"),
    nvg(I("6b47_green", "6b47_emr", "6b47_winteremr"), "ratnik_10t_wood"), nvg("6b47_desert", "ratnik_10t_desert"),
    nvg("6b47_atacsfg", "6b47_fc_b2200_sso"), nvg(I(*fam("opscore")), "opscore_fc_b2200_voevoda"),
]
# 换迷彩：同一系列的护甲 + 染料 → 那种迷彩（TransmuteRecipe，夜视仪开没开等状态跟着走）
DYE = {"green": "green_dye", "wood": "green_dye", "desert": "yellow_dye", "sand": "yellow_dye", "black": "black_dye", "white": "white_dye", "blue": "blue_dye",
       "multicam": "brown_dye", "emr": "lime_dye", "winteremr": "light_gray_dye", "ucp": "light_gray_dye", "atacsfg": "orange_dye", "mm14": "gray_dye", "standard": "cyan_dye"}
FAMS = {
    "6b47": ["6b47_atacsfg", "6b47_desert", "6b47_emr", "6b47_green", "6b47_winteremr"],
    "opscore": fam("opscore"), "panama": fam("panama"), "pastgt": fam("pastgt"), "6b45": fam("6b45"), "iotv": fam("iotv"), "warmor": fam("warmor"),
    "jpc": ["jpc", "jpc_desert"], "uwin": ["uwin", "uwin_desert"], "nato_helmet": ["nato_wood_helmet", "nato_sand_helmet"],
    "nato_chest": ["nato_wood_chestplate", "nato_sand_chestplate"], "gpngv": ["gpngv_nato_wood", "gpngv_nato_desert"], "ratnik": ["ratnik_10t_wood", "ratnik_10t_desert"],
    "reb": [f"reb_backpack_{v}" for v in ("desert", "emr", "green", "multicam", "white")],
}
transmute = []
for f, members in FAMS.items():
    for m in members:
        camo = next((c for c in sorted(DYE, key=len, reverse=True) if m.endswith("_" + c) or f"_{c}_" in m), None)
        if m in ("jpc", "uwin"):
            camo = "green"
        assert camo, m
        others = [x for x in members if x != m]
        transmute.append([I(*others), DYE[camo], m, "equipment", "camo_" + f])

MINE = {ours(n) for n in names}
def full(k): return ("#minecraft:" + k[1:]) if k[0] == "#" else (NS if k in MINE else "minecraft") + ":" + k
def ing(k):
    l = [full(x) for x in k.split("|")]
    return l[0] if len(l) == 1 else l
recipes = {}
def recipe(name, j, group):
    assert name not in recipes, name
    recipes[name] = {**j, **({"group": group} if group else {})}
for w, cells, out, n, cat, group in shaped:
    key = {}
    for c in cells:
        if c and c not in key:
            key[c] = "ABCDEFGH"[len(key)]
    rows = ["".join(key.get(c, " ") for c in cells[i:i + w]) for i in range(0, len(cells), w)]
    recipe(out, {"type": "minecraft:crafting_shaped", "category": cat, "pattern": rows, "key": {v: ing(k) for k, v in key.items()}, "result": {"id": full(out)}}, group)
for cells, out, n, cat, group in loose:
    recipe(out, {"type": "minecraft:crafting_shapeless", "category": cat, "ingredients": [ing(c) for c in cells], "result": {"id": full(out)}}, group)
for src, dye, out, cat, group in transmute:
    recipe(out + "_from_dye", {"type": "minecraft:crafting_transmute", "category": cat, "input": ing(src), "material": ing(dye), "result": {"id": full(out)}}, group)

out = {f"assets/{NS}/{k}": v for k, v in files.items()}
out.update({f"data/{NS}/recipe/{k}.json": json.dumps(v, indent=1, ensure_ascii=False).encode() for k, v in recipes.items()})
for d in ("assets", "data"):
    shutil.rmtree(f"{MOD}/{d}", ignore_errors=True)
os.makedirs(f"{MOD}/src", exist_ok=True)
for k, v in out.items():
    os.makedirs(os.path.dirname(f"{MOD}/{k}"), exist_ok=True)
    open(f"{MOD}/{k}", "wb").write(v)
with open(f"{MOD}/src/resources.in", "w", encoding="utf8", newline="\n") as f:
    f.write("[\n" + "".join(f'    ("{k}", include_bytes!("../{k}")),\n' for k in sorted(out)) + "]\n")
print("文件", len(files), "配方", len(shaped), "+", len(loose), "+", len(transmute))
print("原版就缺图标：", missing)
