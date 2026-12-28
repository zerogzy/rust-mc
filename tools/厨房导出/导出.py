# 森罗物语：厨房（Kaleidoscope Cookery）、烧烤（Kaleidoscope Grilling）的素材 → mods/kaleidoscope_cookery、mods/kaleidoscope_grilling。
# 用法：python -I 导出.py <资源库>（里面有 kaleidoscope_cookery/、kaleidoscope_grilling/，各带 原始文件/*.jar、反编译源码/）
# - assets/、data/：方块状态、模型、贴图、声音、文字、掉落、配方、标签，命名空间照原模组
# - tables/blocks.json：方块表（类、属性、每个状态的外形和光照）和物品表；src/resources.in：上面这些文件的清单
# - 厨房的 tables/boxes.json：盒子模型和关键帧动画；tables/bites.json：摆在桌上一口口吃的菜
# - 烧烤的 tables/skewers.json：烤串的配方；tables/looks.json：烤到几成熟、咬到第几口的模型，调料的颜色
import collections, glob, gzip, io, json, math, os, re, shutil, sys, zipfile
from PIL import Image
LIB = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.abspath(__file__)))
ENG = "../../crates"
KC, KG = "kaleidoscope_cookery", "kaleidoscope_grilling"
VJAR = zipfile.ZipFile(os.path.expandvars(r"%USERPROFILE%/horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"))
VN = set(VJAR.namelist())
def mini(v): return json.dumps(v, ensure_ascii=False, separators=(",", ":")).encode()
def split(ref): return ref.split(":", 1) if ":" in ref else ("minecraft", ref)
def bare(s): return s.replace("minecraft:", "")
facts = json.load(gzip.open("../食物导出/food_facts.json.gz", "rt", encoding="utf8"))
base = json.load(open(ENG + "/sim/data/rules.json", encoding="utf8"))
have, vtags = set(base["items"]), set(base["tags"])
# rules.json 里没有的（展示框这些）看引擎的名字表
have |= {l.split()[1] for l in open("../食物导出/现有名字.txt", encoding="utf8") if l.strip()}
known = {i["id"] for i in facts["items"] if split(i["id"])[0] in (KC, KG)} | {"minecraft:" + n for n in have}
missing = collections.Counter()
DYES = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"]
JARS = {ID: zipfile.ZipFile(glob.glob(f"{LIB}/{ID}/原始文件/*.jar")[0]) for ID in (KC, KG)}

# ---- 盒子模型、关键帧动画（照食物导出里的写法） ----
def java(src):
    for path in glob.glob(src + "/**/*.java", recursive=True): yield os.path.basename(path)[:-5], open(path, encoding="utf8").read()
def java_boxes(src):
    res = {}
    for cls, t in java(src):
        m = re.search(r"LayerDefinition createBodyLayer\(\)\s*\{(.*?)return LayerDefinition\.create\(\w+,\s*(\d+),\s*(\d+)\)", t, re.S)
        if not m: continue
        body = m[1]; root = re.search(r"PartDefinition (\w+) = \w+\.getRoot\(\);", body)
        var_of = {root[1]: ""} if root else {}
        parts = []
        for s in re.finditer(r"(?:PartDefinition (\w+) = )?(\w+)\.addOrReplaceChild\(\s*\"(\w+)\",\s*(CubeListBuilder\.create\(\).*?),\s*(PartPose\.\w+(?:\([^)]*\))?)\s*\);", body, re.S):
            var, parent, name, cubes, pose = s.groups()
            boxes = []; u = v = 0; mirror = False
            for c in re.finditer(r"\.texOffs\((-?\d+),\s*(-?\d+)\)|\.mirror\((\w*)\)|\.addBox\(([^;]*?)\)(?=\s*(?:\.|,\s*PartPose|$))", cubes, re.S):
                if c[1] is not None: u, v = int(c[1]), int(c[2])
                elif c[3] is not None: mirror = c[3] != "false"
                else:
                    a = re.sub(r"^\s*\"\w+\",\s*", "", c[4])
                    g = re.search(r"new CubeDeformation\((-?[\d.]+)F?(?:,\s*(-?[\d.]+)F?,\s*(-?[\d.]+)F?)?\)", a)
                    infl = [float(g[1])] * 3 if g and not g[2] else ([float(g[1]), float(g[2]), float(g[3])] if g else [0.0] * 3)
                    nums = [float(x) for x in re.findall(r"-?\d+(?:\.\d+)?", re.sub(r"new CubeDeformation\([^)]*\)|CubeDeformation\.NONE", "", a))]
                    if len(nums) < 6: continue
                    boxes.append([u, v] + nums[:6] + [infl, mirror])
            pv = [float(x) for x in re.findall(r"-?\d+(?:\.\d+)?", pose)] if "(" in pose else []
            piv = pv[:3] if pose.startswith("PartPose.offset") else [0, 0, 0]
            rot = pv[3:6] if "offsetAndRotation" in pose else (pv[:3] if pose.startswith("PartPose.rotation") else [0, 0, 0])
            parts.append([name, var_of.get(parent, parent), piv + [0] * (3 - len(piv)), rot + [0] * (3 - len(rot)), boxes])
            if var: var_of[var] = name
        res[cls] = {"tex": [int(m[2]), int(m[3])], "parts": parts}
    return res
# {类名.字段名: {"len": 秒, "loop", "ch": [[部件, "rotation"|"position"|"scale", [[时刻, [x, y, z], 0 线性 1 CATMULLROM]…]]]}}，
# 数值照 KeyframeAnimations：degreeVec 换弧度，posVec 的 y 取反，scaleVec 减 1
def java_anims(src):
    res, num = {}, r"(-?[\d.]+)F?"
    for cls, t in java(src):
        if "AnimationDefinition" not in t: continue
        for d in re.finditer(r"AnimationDefinition (\w+) = Builder\.withLength\(" + num + r"\)(.*?)\.build\(\);", t, re.S):
            chans = []
            for c in re.finditer(r"\.addAnimation\(\s*\"(\w+)\",\s*new AnimationChannel\(\s*Targets\.(\w+),\s*new Keyframe\[\]\s*\{(.*?)\}\s*\)\s*\)", d[3], re.S):
                keys = []
                for k in re.finditer(r"new Keyframe\(\s*" + num + r",\s*KeyframeAnimations\.(\w+)\(\s*" + num + r",\s*" + num + r",\s*" + num + r"\),\s*Interpolations\.(\w+)\)", c[3]):
                    x, y, z = float(k[3]), float(k[4]), float(k[5])
                    v = [math.radians(x), math.radians(y), math.radians(z)] if k[2] == "degreeVec" else [x, -y, z] if k[2] == "posVec" else [x - 1, y - 1, z - 1]
                    keys.append([float(k[1]), [round(a, 6) for a in v], 1 if k[6] == "CATMULLROM" else 0])
                chans.append([c[1], c[2].lower(), keys])
            res[f"{cls}.{d[1]}"] = {"len": float(d[2]), "loop": ".looping()" in d[3], "ch": chans}
    return res
# ---- 吃的 ----
MOJ = {"MOVEMENT_SPEED": "speed", "MOVEMENT_SLOWDOWN": "slowness", "JUMP": "jump_boost", "DIG_SPEED": "haste", "DIG_SLOWDOWN": "mining_fatigue",
       "CONFUSION": "nausea", "DAMAGE_BOOST": "strength", "DAMAGE_RESISTANCE": "resistance", "HEAL": "instant_health", "HARM": "instant_damage"}
KCJ = f"{LIB}/{KC}/反编译源码/com/github/ysbbbbbb/kaleidoscopecookery"
KGJ = f"{LIB}/{KG}/反编译源码/cn/breezeth/kaleidoscope_grilling"
def text(p): return open(p, encoding="utf8").read()
def effect(cls, name): return MOJ.get(name, name.lower()) if cls == "MobEffects" else f"{KC}:{name.lower()}"
# TeacupRegistry：喝完剩空杯；ModFoods、FoodBiteRegistry：摆在桌上吃的营养和手里吃的不一样
TEAS = {}
for m in re.finditer(r'registerTeacupData\(\s*"(\w+)",(.*?)\s*\);', text(KCJ + "/init/registry/TeacupRegistry.java"), re.S):
    TEAS[m[1]] = [[effect(e[1], e[2]), int(e[3]), int(e[4] or 0), float(e[5] or 1.0)] for e in re.finditer(r"new MobEffectInstance\((MobEffects|ModEffects)\.(\w+),\s*(\d+)(?:,\s*(\d+))?\)\)(?:,\s*([\d.]+)F)?", m[2])]
BITES, foods = {}, text(KCJ + "/init/ModFoods.java")
for name, const in re.findall(r'registerFoodData\(\s*"(\w+)",\s*FoodBiteRegistry\.FoodData\.create\w*\(\d+, ModFoods\.(\w+)_BLOCK', text(KCJ + "/init/registry/FoodBiteRegistry.java")):
    b = re.search(rf"FoodProperties {const}_BLOCK = new Builder\(\)(.*?)\.build\(\);", foods, re.S)[1]
    n = int(re.search(r"\.nutrition\((\d+)\)", b)[1]); k = float(re.search(r"\.saturationModifier\(([\d.]+)F?\)", b)[1])
    eff = []
    for c, e, args, prob in re.findall(r"MobEffectInstance\((MobEffects|ModEffects)\.(\w+), ([\d, ]+)\), ([\d.]+)F", b):
        a = [int(x) for x in args.split(",")]; eff.append([effect(c, e), a[0], a[1] if len(a) > 1 else 0, float(prob)])
    BITES[name] = [n, k, ".alwaysEdible()" in b, eff]
# 烧烤：效果写在物品类里和 grilling/skewers.json 里（后者优先）；酒馆的效果没装酒馆就没有
KGFX = {}
for m in re.finditer(r'"(\w+)",\s*\(\) -> new (?:EffectFoodItem|DualEffectFoodItem)\((.*?)\)\s*\);', text(KGJ + "/registry/ModItems.java"), re.S):
    ns = {"cookeryEffect": KC + ":", "grillingEffect": KG + ":", "withDefaultNamespace": ""}
    KGFX[m[1]] = [[ns[f] + e, int(d), 0, 1.0] for f, e, d in re.findall(r'(cookeryEffect|grillingEffect|withDefaultNamespace)\("(\w+)"\),\s*(\d+)', m[2])]
KGFX |= {"wedding_candy": [[KG + ":invincible", 300, 0, 1.0]], "mysterious_skewer": [["nausea", 100, 0, 1.0]], "dark_grilling": [["blindness", 200, 0, 1.0]]}
SK = json.loads(JARS[KG].read(f"data/{KG}/grilling/skewers.json"))["skewers"]
for e in SK:
    if e.get("effect"): KGFX[split(e["id"])[1]] = [[bare(e["effect"]), e["effect_seconds"] * 20, 0, 1.0]]

# NeoForge 自带的 c: 标签：写进模组自己的 data/c，和别的模组的合在一起
NEO = {"ingots/iron": ["iron_ingot"], "ingots/gold": ["gold_ingot"], "ingots/copper": ["copper_ingot"], "nuggets/iron": ["iron_nugget"], "nuggets/gold": ["gold_nugget"], "gems/diamond": ["diamond"], "rods/wooden": ["stick"], "dusts/redstone": ["redstone"],
       "glass_blocks/colorless": ["glass"], "crops/wheat": ["wheat"], "crops/carrot": ["carrot"], "crops/potato": ["potato"], "crops/beetroot": ["beetroot"], "gravels": ["gravel"], "sands/red": ["red_sand"], "sands/colorless": ["sand"],
       "fences/wooden": sorted(n for n in have if n.endswith("_fence") and n != "nether_brick_fence"), "bricks/normal": ["brick"], "eggs": ["egg"], "mushrooms": ["brown_mushroom", "red_mushroom"], "cobblestones": ["cobblestone", "mossy_cobblestone", "infested_cobblestone", "cobbled_deepslate"],
       "foods/raw_beef": ["beef"], "foods/raw_pork": ["porkchop"], "foods/raw_chicken": ["chicken"], "foods/raw_mutton": ["mutton"], "foods/raw_cod": ["cod"], "foods/raw_salmon": ["salmon"], "foods/vegetable": ["carrot", "potato", "beetroot"],
       "seeds": ["wheat_seeds", "beetroot_seeds", "melon_seeds", "pumpkin_seeds"], "flour": [], "dough": [], "crops": ["carrot", "potato", "beetroot", "wheat", "cactus", "cocoa_beans", "nether_wart", "pumpkin", "melon", "sugar_cane"]}

# 单独画的模型：汤锅的汤面（ISoupBaseRender.renderSurface：3/16..13/16，贴图取 0..0.625）、大缸的液面（0.125..0.875）
def surface(tex, lo, uv, tint):
    face = {"uv": uv, "texture": "#t"} | ({"tintindex": 0} if tint else {})
    return {"textures": {"t": tex, "particle": tex}, "elements": [{"from": [lo, 0, lo], "to": [16 - lo, 0, 16 - lo], "faces": {"up": face}}]}
WATER, LAVA = "minecraft:block/water_still", "minecraft:block/lava_still"
SURFACES = {
    KC: {**{t: surface(f"{KC}:stockpot/{t}", 3, [0, 0, 10, 10], False) for t in ("default_cooking", "default_finished", "rice_finished")}, "water": surface(WATER, 3, [0, 0, 10, 10], True), "lava": surface(LAVA, 3, [0, 0, 10, 10], False)},
    KG: {"water": surface(WATER, 2, [1, 1, 15, 15], True), "lava": surface(LAVA, 2, [1, 1, 15, 15], True)},
}
# 物品按内容换的模型、方块实体画的模型
PLAIN = {
    KC: [f"item/{n}" for n in ("kitchen_shovel_has_oil", "recipe_item_has_recipe", "transmutation_lunch_bag_has_items", "stockpot_lid_using", "pot_has_oil", "steamer_has_items", "raw_dough_1", "raw_dough_2", "raw_dough_3", "raw_dough_4", "honey", "egg", "oil_in_millstone")] + ["block/plate"]  # 盘子只有烧烤的串盘用
        + [f"block/carpet/chair/{c}" for c in DYES] + [f"block/carpet/table/{c}_{p}" for c in DYES for p in ("single", "left", "middle", "right")],
    KG: [f"item/seasoning_states/pending_{k}" for k in range(1, 9)] + ["item/seasoning_special_states/remaining_0"] + [f"item/seasoning_special_states/remaining_{k}_variant_{v}" for k in range(1, 9) for v in range(8)] + [f"item/oil_pot_{o}" for o in ("canola", "secret_chili", "premium_chili")],
}
# 方块本身不画，全靠方块实体：调料瓶（RenderShape.INVISIBLE）
INVISIBLE = {"seasoning_bottle"}
# 只在有别的模组时才用得上的，和代码里照着写的
SKIP = {"create", KG + ":clear_seasoning", KG + ":cold_houttuynia", KG + ":skewer_recipe_book"}
CTAGS = {}

def spice_colors(png):
    """SeasoningColorProvider：贴图中间一半里最多的两种颜色。"""
    im = Image.open(io.BytesIO(png)).convert("RGBA"); w, h = im.size; cnt = collections.Counter()
    for y in range(h // 4, h * 3 // 4):
        for x in range(w // 4, w * 3 // 4):
            r, g, b, a = im.getpixel((x, y))
            if a >= 48: cnt[r << 16 | g << 8 | b] += 1
    top = [c for c, _ in sorted(cnt.items(), key=lambda t: -t[1])[:2]] or [12086085, 14722410]
    if len(top) == 1: c = top[0]; top.append(int((c >> 16 & 255) * 0.78) << 16 | int((c >> 8 & 255) * 0.78) << 8 | int((c & 255) * 0.78))
    return top

def export(ID):
    MOD, NS, JAR = f"../../mods/{ID}", ID + ":", JARS[ID]
    JN = JAR.namelist(); JS = set(JN)
    def js(p): return json.loads(JAR.read(p).decode("utf-8-sig"))
    def short(s): return bare(s.replace(NS, ""))
    blocks = [b for b in facts["blocks"] if b["id"].startswith(NS)]
    items = [i for i in facts["items"] if i["id"].startswith(NS)]
    out = {}
    zh, en = js(f"assets/{ID}/lang/zh_cn.json"), js(f"assets/{ID}/lang/en_us.json")
    # 26.3 的按键分类标题叫 key.category.<命名空间>.<路径>，1.21.1 的叫 key.categories.<名字>
    for lang in (zh, en):
        for k in [k for k in lang if k.startswith("key.categories.")]:
            lang[f"key.category.{ID}.{k.removeprefix('key.categories.')}"] = lang[k]
    out[f"assets/{ID}/lang/en_us.json"], out[f"assets/{ID}/lang/zh_cn.json"] = mini(en), mini(zh)
    print("没译的", [k for k in en if k not in zh])

    # ---- 外观 ----
    done = set()
    MOVED = {"block/chain": "block/iron_chain"}  # 26.3 改了名的贴图
    def texture(ref):
        """要用的贴图带上；返回写进模型的名字。"""
        ns, t = split(ref)
        if ns == "minecraft": t = MOVED.get(t, t)
        p = f"assets/{ns}/textures/{t}.png"
        if ns == "minecraft":
            if p in VN: return "minecraft:" + t
            # 26.3 没有的旧贴图：模组自己带的那张放到自己名下
            if p not in JS: missing["贴图 " + ref] += 1; return ref
            out[f"assets/{ID}/textures/minecraft/{t}.png"] = JAR.read(p); return f"{ID}:minecraft/{t}"
        if ns != ID:
            if f"assets/{ns}/textures/{t}.png" not in JARS[ns].namelist(): missing["贴图 " + ref] += 1
            return ref  # 烧烤用厨房的（它是前置）
        if p not in JS: missing["贴图 " + ref] += 1; return ref
        out[p] = JAR.read(p)
        if p + ".mcmeta" in JS: out[p + ".mcmeta"] = JAR.read(p + ".mcmeta")
        return ref
    def tidy(j):
        for k in ("credit", "groups", "texture_size", "render_type", "format_version", "overrides", "loader"): j.pop(k, None)
        for e in j.get("elements", []):
            for k in ("name", "color", "uuid", "box_uv"): e.pop(k, None)
        if "textures" in j: j["textures"] = {k: v if v[0] == "#" else texture(v) for k, v in j["textures"].items()}
        if "parent" in j: model(j["parent"])
        return j
    def model(ref):
        ns, p = split(ref); q = f"assets/{ns}/models/{p}.json"
        if ns == "minecraft" or (ns, p) in done or q not in JS and ns != ID: return
        done.add((ns, p)); j = js(q)
        assert "transform" not in j, p
        if j.get("loader") == "neoforge:separate_transforms":
            # 拿在手里是立体的，界面、展示框里是平的
            for k, v in j["perspectives"].items(): out[f"assets/{ID}/models/{p}__{k}.json"] = mini(tidy(v))
            j = j["base"]
        assert "loader" not in j, p
        out[q] = mini(tidy(j))
    def refs(v):
        if isinstance(v, dict):
            if isinstance(v.get("model"), str): yield v["model"]
            for x in v.values(): yield from refs(x)
        elif isinstance(v, list):
            for x in v: yield from refs(x)
    def blank(v):
        if isinstance(v, dict): return {k: "minecraft:block/air" if k == "model" else blank(x) for k, x in v.items()}
        return [blank(x) for x in v] if isinstance(v, list) else v
    for p in JN:
        m = re.match(r"assets/(\w+)/blockstates/(\w+)\.json$", p)
        if not m: continue
        s = js(p)
        if m[2] in INVISIBLE: s = blank(s)
        else:
            for r in refs(s): model(r)
        out[p] = mini(s)
    def flat(n): return {"type": "minecraft:model", "model": NS + "item/" + n}
    for i in items:
        n = short(i["id"]); p = f"assets/{ID}/models/item/{n}.json"
        if p not in JS: missing["物品模型 " + n] += 1; continue
        j = js(p); m = flat(n)
        if j.get("loader") == "neoforge:separate_transforms":
            m = {"type": "minecraft:select", "property": "minecraft:display_context", "cases": [{"when": k, "model": flat(f"{n}__{k}")} for k in j["perspectives"]], "fallback": m}
        elif not any(k in j for k in ("parent", "elements", "textures")):
            # 只有 overrides 的：平常是属性为 0 的那一条，别的在代码里选
            m["model"] = next(o["model"] for o in j["overrides"] if set(o["predicate"].values()) == {0.0})
        elif j.get("parent") == "builtin/entity":
            # 串盘（SkewerPlateItemRenderer）：盘子，加上盘里的串（代码里画）
            j["parent"] = f"{NS}item/{n}_base"; out[p] = mini(tidy(j)); done.add((ID, "item/" + n))
        model(m.get("model") or m["fallback"]["model"])
        out[f"assets/{ID}/items/{n}.json"] = mini({"model": m})
    for m in PLAIN[ID]: model(NS + m)
    for n, m in SURFACES[ID].items(): out[f"assets/{ID}/models/surface/{n}.json"] = mini(tidy(m))
    for n in JN:
        if m := re.match(rf"assets/{ID}/models/(chopping_board/.+)\.json$", n): model(NS + m[1])
        if re.match(rf"assets/{ID}/textures/(mob_effect|entity|particle|models|gui)/.+\.png(\.mcmeta)?$", n) or re.match(rf"assets/{ID}/textures/block/(millstone|cold_cut_ham_slices|teapot|trash_can)\.png$", n): out[n] = JAR.read(n)
        if re.match(rf"assets/{ID}/(particles/\w+\.json|sounds/.+\.ogg|models/item_render_replacer\.json)$", n) or re.match(rf"data/{ID}/(damage_type|datamap)/\w+\.json$|data/minecraft/tags/damage_type/\w+\.json$", n): out[n] = JAR.read(n)
        # 农夫装穿在身上的图在原模组里放在 minecraft 命名空间下
        if m := re.match(r"assets/minecraft/textures/models/armor/cookery_(farmer_layer_\d\.png)$", n): out[f"assets/{ID}/textures/models/armor/{m[1]}"] = JAR.read(n)
    out.pop(f"assets/{ID}/models/item_render_replacer.json", None)
    out[f"assets/{ID}/sounds.json"] = mini(js(f"assets/{ID}/sounds.json"))
    if ID == KG:
        # 串在烤架上的熟度（skewer_cooking_stage 0.2..1）、吃到第几口（skewer_bite_stage 0.25..1）
        looks = {}
        for i in items:
            n = short(i["id"]); p = f"assets/{ID}/models/item/{n}.json"; ov = {"cook": [], "bite": []}
            for o in js(p).get("overrides", []) if p in JS else []:
                pr = o["predicate"]; k = {f"{NS}skewer_cooking_stage": "cook", f"{NS}skewer_bite_stage": "bite"}.get(next(iter(pr))) if len(pr) == 1 else None
                if k: model(o["model"]); ov[k].append(o["model"])
            if ov["cook"] or ov["bite"]: looks[n] = ov
        spice = {}
        for rid in [NS + "green_chili_powder", NS + "sichuan_pepper", NS + "onion_powder", "minecraft:redstone", "minecraft:gunpowder", NS + "houttuynia_powder", NS + "totem_powder", NS + "dragon_egg_powder"]:
            ns, n = split(rid)
            if ns == "minecraft": png = VJAR.read(f"assets/minecraft/textures/item/{n}.png")
            else: png = JAR.read("assets/{}/textures/{}.png".format(*split(js(f"assets/{ns}/models/item/{n}.json")["textures"]["layer0"])))
            spice[rid] = spice_colors(png)
        out["tables/looks.json"] = mini({"skewers": looks, "spice": spice})
        out["tables/skewers.json"] = mini([[short(e["id"]), short(e["cooked_result"]), e["ingredients"]] for e in SK if e.get("ingredients") and e.get("cooked_result")])
    else:
        src = f"{LIB}/{ID}/反编译源码"
        out["tables/boxes.json"] = mini({"boxes": java_boxes(src), "anims": java_anims(src)})
        out["tables/bites.json"] = mini(BITES)

    # ---- 方块 ----
    shapes = []
    def shape(bs):
        bs = [[round(v, 5) for v in b] for b in bs]
        if bs not in shapes: shapes.append(bs)
        return shapes.index(bs)
    def clss(l): return [n for n in (c.split(".")[-1].split("$")[-1] for c in l) if not n.isdigit()]
    rows, total = [], 0
    for b in blocks:
        props = []
        for p in b["properties"]:
            d = b["default"][p["name"]]; props.append([p["name"], [d] + [x for x in p["values"] if x != d]])
        byprops = {tuple(sorted(x["props"].items())): x for x in b["states"]}
        def each(i, cur):
            if i == len(props): yield dict(cur); return
            for v in props[i][1]: yield from each(i + 1, cur + [(props[i][0], v)])
        states = []
        for st in each(0, []):
            x = byprops[tuple(sorted(st.items()))]
            states.append([shape(x["collision"]), shape(x["outline"]), x["light"], int(x["occludes"])])
        total += len(states)
        if len({tuple(s) for s in states}) == 1: states = states[:1]
        k = next(i for i, c in enumerate(b["classes"]) if c.startswith("net.minecraft.world."))
        rows.append(dict(name=short(b["id"]), classes=clss(b["classes"][:k]), vanilla=clss(b["classes"][k:]), props=props, states=states, hardness=b["destroy_time"],
            resistance=b["explosion_resistance"], sound=bare(b["sound"]), color=b["map_color"], tool=b["requires_tool"], lava=b["ignited_by_lava"], instrument=b["instrument"],
            push=b["push_reaction"], offset=bool(b["offset"]), ticks=any(x["random_ticks"] for x in b["states"])))

    # ---- 物品，按创造栏的次序 ----
    tabs = [t for t in facts["tabs"] if t["id"].startswith(NS)]
    byid = {i["id"]: i for i in items}
    block_ids = {b["id"] for b in blocks}
    def maps(k):
        p = f"data/neoforge/data_maps/item/{k}.json"
        return js(p)["values"] if p in JS else {}
    def item(rid, tab):
        i = byid[rid]; c = i["components"] if isinstance(i["components"], dict) else {}
        r = {"name": short(rid), "classes": clss(k for k in i["classes"] if not k.startswith("net.minecraft.")), "tab": tab}
        if i.get("block") in block_ids: r["block"] = short(i["block"])
        if (m := c.get("minecraft:max_stack_size", 64)) != 64: r["stack"] = m
        if m := c.get("minecraft:max_damage"): r["damage"] = m
        if i.get("remainder"): r["left"] = i["remainder"]
        if v := maps("compostables").get(rid): r["compost"] = v["chance"]
        if v := maps("furnace_fuels").get(rid): r["fuel"] = v["burn_time"]
        # 攻击伤害、攻速（加在基础值上的）
        l = {bare(a["type"]).split(".")[1]: round(a["amount"], 3) for a in c.get("minecraft:attribute_modifiers", {}).get("modifiers", []) if a["slot"] == "mainhand"}
        if l: r["hit"] = [l.get("attack_damage", 0), l.get("attack_speed", 0)]
        f = c.get("minecraft:food")
        if f:
            left = f.get("using_converts_to")
            if left: r["left"] = left["id"]
            if f.get("effects"): r["effects"] = [[bare(e["effect"]["id"]), e["effect"].get("duration", 0), e["effect"].get("amplifier", 0), e.get("probability", 1.0)] for e in f["effects"]]
            r["food"] = [f["nutrition"], f["saturation"], bool(f.get("can_always_eat")), f.get("eat_seconds", 1.6)]
        n = r["name"]
        if ID == KC and n in TEAS: r["food"], r["effects"], r["left"] = [0, 0.0, True, 1.6], TEAS[n], NS + "empty_cup"
        if n == "clay_pot_milk_tea": r["food"], r["left"] = [0, 0.0, True, 1.6], "minecraft:flower_pot"
        if n == "bamboo_tube_rice": r["left"] = "minecraft:bamboo"
        if ID == KG and n in KGFX: r["effects"] = KGFX[n]
        return r
    order, seen = [], set()
    for k, t in enumerate(tabs):
        for i in t["items"]:
            if i["id"] in byid and i["id"] not in seen: seen.add(i["id"]); order.append(item(i["id"], k))
    order += [item(i, None) for i in byid if i not in seen]
    out["tables/blocks.json"] = mini(dict(shapes=shapes, blocks=rows, items=order, tabs=[[short(t["id"]), short(t["icon"])] for t in tabs]))

    # ---- 标签：引擎里没有的原版名字、别的模组的去掉 ----
    def ident(v): return v if isinstance(v, str) else v["id"]
    itags, used = set(CTAGS), set()
    for p in JN:
        m = re.match(r"data/(\w+)/tags/(item|block)/(.+)\.json$", p)
        if not m or m[1] not in (KC, KG, "farmersdelight", "c", "minecraft"): continue
        j = js(p); j["values"] = [ident(v) for v in j["values"] if ident(v)[0] == "#" or ident(v) in known or m[2] == "block" and ident(v) in block_ids]
        out[p] = mini(j)  # 空的也要写：别的标签引用着它，缺了那一个整个不加载
        if m[2] == "item":
            itags.add(f"{m[1]}:{m[3]}"); used |= {v[1:] for v in j["values"] if v[0] == "#"}
    def lack(t):
        """标签 `t` 没人写过：是 NeoForge 的就照它写一份，不认识的写空的。"""
        if t in itags or bare(t) in vtags or t.startswith("minecraft:"): return
        ns, n = split(t)
        if ns == "c" and n in NEO or n.startswith("dyes/"): l = NEO.get(n) or [n[5:] + "_dye"]
        else: l = []; missing["标签 " + t] += 1
        out[f"data/{ns}/tags/item/{n}.json"] = mini({"values": ["minecraft:" + x for x in l if x in have]}); itags.add(t)
    for t in sorted(used): lack(t)
    # NeoForge 也有同名的：模组只加自己的，原版那几样照它补上
    for t in sorted(itags):
        ns, n = split(t); p = f"data/{ns}/tags/item/{n}.json"
        if ns == "c" and n in NEO and p in out:
            j = json.loads(out[p]); j["values"] += [v for x in NEO[n] if x in have and (v := "minecraft:" + x) not in j["values"]]; out[p] = mini(j)

    # ---- 配方 ----
    SWAP = {"minecraft:chain": "minecraft:iron_chain", "minecraft:quartz": "minecraft:amethyst_shard", "minecraft:glowstone_dust": "minecraft:torch", "minecraft:blaze_powder": "minecraft:torch"}
    def vanilla(t):
        p = f"data/minecraft/tags/item/{t}.json"
        if p not in VN: return []
        l = []
        for v in json.loads(VJAR.read(p))["values"]:
            v = ident(v); l += vanilla(bare(v[1:])) if v[0] == "#" else [v]
        return l
    def ing(v):
        if isinstance(v, list): l = [x for x in map(ing, v) if x]; return sum(([x] if isinstance(x, str) else x for x in l), []) or None
        assert set(v) <= {"tag", "item"}, v
        if "tag" in v:
            t = v["tag"]
            if t.startswith("minecraft:") and bare(t) not in vtags:
                if l := [x for x in vanilla(bare(t)) if x in known]: return l
                missing["标签 " + t] += 1; return None
            lack(t); return "#" + t
        n = v["item"]
        if n not in known: n = SWAP.get(n, n)
        if n in known: return n
        missing["原料 " + n] += 1; return None
    count, lost = collections.Counter(), []
    for p in sorted(JN):
        if not re.match(r"data/\w+/recipe/.*\.json$", p): continue
        j = js(p); t = j["type"]
        if "neoforge:conditions" in j or t in SKIP or split(t)[0] in SKIP: continue
        ok = True
        if "key" in j: j["key"] = {a: ing(b) for a, b in j["key"].items()}; ok = None not in j["key"].values()
        if "ingredients" in j: j["ingredients"] = [ing(x) for x in j["ingredients"]]; ok &= None not in j["ingredients"]
        for k in ("ingredient", "template", "base", "addition", "carrier"):
            if j.get(k): j[k] = ing(j[k]); ok &= j[k] is not None  # carrier 是 [] 的：不用容器盛
        for r in j["result"] if isinstance(j["result"], list) else [j["result"]]:
            if r["id"] not in known: missing["产物 " + r["id"]] += 1; ok = False
        if ok: out[p] = mini(j); count[t] += 1
        else: lost.append(p.split("/recipe/")[1])
    CTAGS.update(dict.fromkeys(itags))

    # ---- 掉落（换成 26.3 的写法） ----
    def cond(c):
        t = bare(c["condition"])
        if t == "survives_explosion": return {"type": "minecraft:survives_explosion"}
        if t == "block_state_property": return {"type": "minecraft:match_block", "blocks": c["block"], "state": c.get("properties", {})}
        if t == "random_chance": return {"type": "minecraft:table_bonus", "enchantment": "minecraft:fortune", "chances": [c["chance"]]}
        if t == "table_bonus": return {"type": "minecraft:table_bonus", "enchantment": c["enchantment"], "chances": c["chances"]}
        if t == "inverted": x = cond(c["term"]); return x and {"type": "minecraft:inverted", "term": x}
        if t == "any_of": return {"type": "minecraft:any_of", "terms": [x for x in map(cond, c["terms"]) if x]}
        if t == "match_tool": return {"type": "minecraft:match_tool", "predicate": {"items": c["predicate"]["items"]}} if "items" in c["predicate"] else None  # 精准采集：引擎没有附魔
        raise ValueError(t)
    def lacking(v):
        """掉的是引擎里没有的物品：只去掉这一条，留着的话整张表都不掉。"""
        if not (isinstance(v, dict) and bare(v.get("type", "")) == "item" and v["name"] not in known): return False
        missing["掉落 " + v["name"]] += 1; return True
    def loot(v):
        if isinstance(v, list): return [loot(x) for x in v if not lacking(x)]
        if not isinstance(v, dict): return v
        v = {k: loot(x) if k not in ("conditions", "functions") else x for k, x in v.items() if k not in ("name", "random_sequence") or k == "name" and "type" in v}
        if l := [x for x in map(cond, v.pop("conditions", [])) if x]: v["condition"] = l[0] if len(l) == 1 else {"type": "minecraft:all_of", "terms": l}
        l = [f for f in v.pop("functions", []) if bare(f["function"]) != "copy_components"]
        if l: v["modifier"] = [{"type": f["function"]} | {k: x for k, x in f.items() if k != "function"} for f in l]
        return v
    for p in JN:
        if re.match(rf"data/{ID}/loot_table/blocks/.+\.json$", p): out[p] = mini(loot(js(p)))
    if ID == KG:  # jar 里没有的：按标签登记的进方块事件、代码里的掉落修改要的登记
        out[f"data/{KG}/tags/block/pepper_leaves.json"] = mini({"values": [f"{KG}:pepper_leaves"]})
        out[f"data/{KG}/loot_modifiers/village_pepper.json"] = mini({"type": f"{KG}:village_pepper", "conditions": []})
        out["data/neoforge/loot_modifiers/global_loot_modifiers.json"] = mini({"replace": False, "entries": [f"{KG}:village_pepper"]})
    for d in ("assets", "data", "tables"): shutil.rmtree(f"{MOD}/{d}", ignore_errors=True)
    os.makedirs(MOD + "/src", exist_ok=True)
    for k, v in out.items():
        os.makedirs(os.path.dirname(f"{MOD}/{k}"), exist_ok=True)
        open(f"{MOD}/{k}", "wb").write(v)
    with open(f"{MOD}/src/resources.in", "w", encoding="utf8", newline="\n") as f:
        f.write("[\n" + "".join(f'    ("{k}", include_bytes!("../{k}")),\n' for k in sorted(out) if not k.startswith("tables/")) + "]\n")
    print(ID, "方块", len(blocks), "状态", total, "外形", len(shapes), "物品", len(order), "文件", len(out), "字节", sum(map(len, out.values())))
    print("配方", dict(count), "原料或产物缺了没导出的", lost)
    print("声音", sorted({r["sound"] for r in rows}))

for ID in (KC, KG): export(ID)
print("缺的", dict(missing))
