# Point Blank 2.2.0 的素材 → 引擎用的文件。用法：python -I 导出.py <资源库\pointblank>
# 全写进 mods/pointblank：
# - assets/、data/、src/resources.in：模型、动作、贴图、声音、物品图标、文字，普通配方、掉落表、标签
# - tables/{guns,recipes}.json：枪、配件、弹药的数据，打印机配方；src/table.rs：物品表
# 作者 vic4games，保留所有权利：只自己用，发布前必须拿到授权或换掉。
# 没有现成图标的配件、弹药先用 geo 的 example 画好放在 图标\ 里（缺了会打印出命令）。
import json, os, re, shutil, sys, glob
import io
SRC = os.path.abspath(sys.argv[1])
os.chdir(os.path.dirname(os.path.realpath(__file__)))
# 下文会清空旧资源，拒绝在脱离所属模组的副本里运行。
if os.path.basename(os.path.dirname(os.getcwd())) != "pointblank" or not os.path.isfile("../Cargo.toml"):
    sys.exit("导出脚本不在 pointblank 模组目录下")
from PIL import Image
MOD = ".."
NS = "pointblank"
A = SRC + "/资源/assets/pointblank"
D = SRC + "/资源/data/pointblank"
J = SRC + "/反编译源码"
files = {}
def text(p): return open(p, encoding="utf8").read()
def data(p): return open(p, "rb").read()
def mini(v): return json.dumps(v, separators=(",", ":"), ensure_ascii=False).encode()
def src(n):
    for r, _, fs in os.walk(J):
        if n + ".java" in fs: return text(os.path.join(r, n + ".java"))

# ---- 枪 ----
guns = [json.loads(text(f)) for f in sorted(glob.glob(D + "/items/*.json"))]
order = re.findall(r'"(\w+)"', re.search(r"GUN_ITEM_NAMES\s*=\s*(.*?);", src("GunRegistry"), re.S)[1])
rank = {n: i for i, n in enumerate(order)}
guns.sort(key=lambda g: (rank.get(g["name"], 999), g["name"]))

# ---- 配件（AttachmentRegistry）----
SIGHT = "sights_group ar_sightsandscopes m16_sightsandscopes deagle_sights snipers_sights sl8_sights sub_sight"
SOP = "sights_group ar_sightsandscopes sopmod_group m16_sightsandscopes deagle_sights snipers_sights sl8_sights sub_sight"
LONG = "sights_group ar_sightsandscopes sopmod_group m16_sightsandscopes deagle_sights snipers_sights sl8_sights"
BIGS = "ar_sightsandscopes sopmod_group m16_sightsandscopes snipers_sights sl8_sights"
SNIP = "snipers_sights m16_sightsandscopes sl8_sights"
att = []
def add(name, cat, groups="", *features, **k): att.append(dict(name=name, category=cat, groups=groups.split(), features=list(features), **k))
def aim(z, bob=1.0, **k): return dict(type="AIMING", zoom=z, viewBobbing=bob, **k)
def dot(off, tex="textures/item/reticledot_new.png"): return dict(type="RETICLE", texture=tex, parallax=True, maxAngularOffset=off)
def pip(tex, z, mask=None):
    d = dict(type="PIP", overlayTexture=f"textures/gui/{tex}.png", parallax=True, zoom=z)
    if mask: d["maskTexture"] = f"textures/gui/{mask}.png"
    return d
def recoil(x, **k): return dict(type="RECOIL", recoilModifier=x, **k)
def accuracy(x): return dict(type="ACCURACY", accuracyModifier=x)
def flash(effect, default=True, phase="FIRING"): return dict(type="MUZZLEFLASH", condition={"isUsingDefaultMuzzle": default}, effects=[dict(phase=phase, name=effect)])
def mode(m): return {"selectedFireMode": m}
add("moa", "scope", SOP, dot(2.5), aim(.3))
add("delta", "scope", SOP, dot(5), aim(.3))
add("moa_hg", "scope", "hg_sights", dot(2.5), aim(.3))
add("operatorreflex", "scope", SIGHT, dot(5), aim(.3))
for n in ("holographic", "holographic_em", "holographic558"): add(n, "scope", SIGHT, dot(5, "textures/item/reticle4.png"), aim(.3))
add("aimpoint", "scope", SOP, dot(5), aim(.3))
for n in ("aimpoint_t2", "srs", "rspec"): add(n, "scope", SIGHT, dot(5), aim(.3))
add("acog", "scope", LONG, pip("acog_pip", .8), aim(.45), compatibleAttachmentGroups=["sub_sight"])
add("specter", "scope", LONG, pip("starscope_pip", .8), aim(.45), compatibleAttachmentGroups=["sub_sight"])
add("hamr", "scope", LONG, pip("starscope_pip", .8), aim(.45, .5), dict(type="PARTVISIBILITY", parts=[dict(name="shroud", visible=True, condition={"hasAttachment": "delta"})]), compatibleAttachmentGroups=["sub_sight"], defaultAttachments=["delta"])
add("hi_red", "scope", LONG, pip("hi_redscope_pip", .6, "hi_red_mask"), aim(.6), compatibleAttachments=["hi_red_zoom"])
add("hi_red_zoom", "scope", "", pip("hi_redscope2_pip", .8, "hi_red_mask"), aim(.65))
add("eaglescope", "scope", BIGS, pip("starscope_pip", .85), aim(.57, .4), compatibleAttachmentGroups=["sights_group"])
add("spear", "scope", BIGS, pip("starscope_pip", .8), aim(.5))
add("spearblack", "scope", BIGS, pip("starscope_pip", .8), aim(.5))
add("hawk_scope", "scope", SNIP, pip("l96scope_pip", .83), aim(.6), compatibleAttachmentGroups=["sights_group"])
add("wolf_scope", "scope", SNIP, pip("scope_pip", .84), aim(.6))
add("drake_scope", "scope", SNIP, pip("scope_pip", .84), aim(.6))
add("precision_scope", "scope", SNIP, pip("scope_pip", .81), aim(.6), compatibleAttachmentGroups=["sights_group"])
add("cantedrail", "rail", "sopmod_group m16_sightsandscopes", compatibleAttachmentGroups=["sights_group"])
add("ar_muzzlebrake", "muzzle", "ar_muzzle xm7_muzzle ak_muzzle", recoil(.8))
add("smg_muzzlebrake", "muzzle", "smg_muzzle", recoil(.8))
add("p30l_compensator", "muzzle", "", recoil(.8))
QUIET = "description.pointblank.supressesWeapon"
for n, g in (("ar_suppressor", "ar_muzzle ar_suppressors"), ("ar_suppressor_tan", "ar_muzzle ar_suppressors"), ("xm7_suppressor", "xm7_muzzle"), ("ak_suppressor", "ak_muzzle"), ("smg_suppressor", "smg_muzzle smg_suppressors")):
    add(n, "muzzle", g, flash("muzzle_flash_small"), recoil(1.2), description=QUIET)
for n, g in (("rf_suppressor", "rf_muzzle rf_suppressors"), ("hp_suppressor", ""), ("sg_suppressor", "")):
    add(n, "muzzle", g, flash("muzzle_flash"), recoil(1.2), description=QUIET)
for n, g, x in (("foregrip", "underbarrel underbarrel_extra", .6), ("foregrip_tan", "underbarrel underbarrel_extra", .6), ("shortgrip", "underbarrel underbarrel_extra", .75), ("stubbygriptan", "underbarrel underbarrel_extra", .75),
                ("stubbygrip", "underbarrel underbarrel_extra", .75), ("heragrip", "underbarrel_2 underbarrel_extra", .6), ("ak_romgrip", "", .75)): add(n, "underbarrel", g, recoil(x))
for n in ("m9_stock", "glockstock"): add(n, "stock", "", recoil(.5), accuracy(3.0))
add("m16a3kit", "scope", "", aim(.25, condition={"doesNotHaveAttachmentInCategory": "scope"}), dict(type="PARTVISIBILITY", parts=[dict(name="carryhandle", visible=False, condition={"hasAttachmentGroup": "m16_sightsandscopes"})]),
    description="description.pointblank.allowsSightsetc", compatibleAttachmentGroups=["m16_sightsandscopes", "underbarrel", "underbarrel_2"], compatibleAttachments=["m203launcher", "ulg99cannon", "m870modshotgun"])
add("star15mod3receiver", "receiver", "", dict(type="FIREMODE", fireModes=[dict(name="automatic", type="AUTOMATIC", displayName="label.pointblank.fireMode.automatic")]))
add("scarl_iss", "muzzle", "ar_suppressors", flash("muzzle_flash_small"), recoil(1.2), description=QUIET)
SHAKE = dict(shakeRecoilDuration=350, shakeRecoilAmplitude=2.0, shakeRecoilSpeed=2.0)
def under(m, part, *f): return [*f, dict(type="PARTVISIBILITY", parts=[dict(name=part, visible=True, condition={"isGunInHands": False})]), dict(type="ACTIVEMUZZLE", condition=mode(m))]
for n, g in (("m203launcher", "underbarrel_extra"), ("gp25", ""), ("fn40", "")):
    add(n, "underbarrel", g, dict(type="FIREMODE", fireModes=[dict(name="grenade_launcher", type="SINGLE", displayName="label.pointblank.fireMode.grenade", ammo="grenade40mm", maxAmmoCapacity=1, rpm=127, damage=0.0, isUsingDefaultMuzzle=False, fireAnimations=[dict(name="animation.model.firegrenade")], **SHAKE)]),
        dict(type="SOUND", condition=mode("grenade_launcher"), fireSound="mgl_shoot", fireSoundVolume=6), flash("launcher_muzzle", False), recoil(1.1, condition=mode("grenade_launcher")), *under("grenade_launcher", "launchermain"))
MUTED = "//m870modshotgun/sg_suppressor"
add("m870modshotgun", "underbarrel", "underbarrel_extra", dict(type="FIREMODE", fireModes=[dict(name="shotgun", type="SINGLE", displayName="label.pointblank.fireMode.shotgun", ammo="ammo12gauge", maxAmmoCapacity=8, rpm=300, damage=.8, pelletSpread=.1, pelletCount=30, isUsingDefaultMuzzle=False, fireAnimations=[dict(name="animation.model.fireshotgun")], **SHAKE)]),
    dict(type="SOUND", fireSounds=[dict(sound="m870", volume=6, condition={"allOf": [mode("shotgun"), {"not": {"hasAttachmentAtPathPrefix": MUTED}}]}), dict(sound="spas12_silenced", volume=1, condition={"allOf": [mode("shotgun"), {"hasAttachmentAtPathPrefix": MUTED}]})]),
    flash("muzzle_flash", False), *under("shotgun", "shotgunmain"), compatibleAttachments=["sg_suppressor"])
add("ulg99cannon", "underbarrel", "underbarrel_extra", dict(type="FIREMODE", fireModes=[dict(name="laser_cannon", type="SINGLE", displayName="label.pointblank.fireMode.laser", ammo="ammolasercharge", maxAmmoCapacity=10, rpm=80, damage=25.0, isUsingDefaultMuzzle=False, fireAnimations=[dict(name="animation.model.firelaser")], prepareFireAnimations=[dict(name="animation.model.preparefire", duration=570)], **SHAKE)]),
    dict(type="SOUND", condition=mode("laser_cannon"), fireSound="laser", fireSoundVolume=6), flash("laser", False, "HIT_SCAN_ACQUIRED"), *under("laser_cannon", "lasermain"))
for n, g, t in (("m4sopmodii_bartender", "m4sopmodii_skins", "skin_sopmod_bartender"), ("m4a1_asiimov", "m4a1_skins", "skin_m4a1_asiimov"), ("l96a1_hyperbeast", "l96a1_skins", "skin_l96a1_hyperbeast")):
    add(n, "skin", g, dict(type="SKIN", texture=f"textures/item/{t}.png"))

# ---- 弹药（AmmoRegistry）----
ammo = [dict(name=n) for n in "ammocreative ammo9mm ammo45acp ammo57 ammo357 ammo50ae ammo46 ammo545 ammo556 ammo68 ammo762 ammo762x51 ammo338lapua ammo50bmg ammo12gauge ammolasercharge".split()]
def shot(name, gravity, power, volume, trails, boom="explosion", speed=50.0, **k): ammo.append(dict(name=name, projectile=dict(speed=speed, gravity=gravity, trails=trails, explosion=dict(power=power, volume=volume, effects=[boom, "debris"]), **k)))
shot("grenade20mm", .05, 2, 6, ["grenade_trail"])
shot("grenade40mm", .08, 3, 8, ["grenade_trail"])
shot("smaw_rocket", .005, 4, 8, ["chem_trail", "rocket_exhaust_plume"])
shot("at4_rocket", .005, 4, 8, ["chem_trail", "rocket_exhaust_plume"])
shot("javelin_rocket", .002, 7, 10, ["javelin_trail", "rocket_exhaust_plume"], "explosion_big", topDown=True)
shot("grenade", .03, 4, 4, [], speed=25.0, life=5000, ricochet=True)
MISC = ["processor", "guninternals", "motor", "gunmetal_mesh", "gunmetal_ingot", "gunmetal_nugget"]
BLOCKS = ["workstation", "printer"]

# ---- 模型、动作、贴图、声音 ----
def display(name):
    j = json.loads(text(f"{A}/models/item/{name}.json")); j = j.get("base", j)
    out = {}
    for k in ("thirdperson_righthand", "thirdperson_lefthand", "firstperson_righthand", "firstperson_lefthand", "ground", "fixed"):
        d = j.get("display", {}).get(k)
        if d: out[k] = [d.get("rotation", [0, 0, 0]), d.get("translation", [0, 0, 0]), d.get("scale", [1, 1, 1])]
    return out
def tex(p, quiet=False):
    p = p.removeprefix("pointblank:")
    f = f"{A}/{p}"
    if os.path.exists(f): files[p] = data(f)
    elif not quiet: print("没有贴图", p)
models = [g["name"] for g in guns] + [a["name"] for a in att] + [a["name"] for a in ammo] + MISC[:3]
shown = {}
for n in models:
    f = f"{A}/geo/item/{n}.geo.json"
    if not os.path.exists(f): continue
    files[f"geo/{n}.json"] = mini(json.loads(text(f)))
    tex(f"textures/item/{n}.png")
    shown[n] = display(n)
for n in ("left_arm", "right_arm"): files[f"geo/{n}.json"] = mini(json.loads(text(f"{A}/geo/item/{n}.geo.json")))
for n in BLOCKS:
    files[f"geo/{n}.json"] = mini(json.loads(text(f"{A}/geo/block/{n}.geo.json")))
    tex(f"textures/block/{n}.png"); shown[n] = display(n)
files["animations/printer.json"] = mini(json.loads(text(A + "/animations/block/printer.animation.json")))
for f in glob.glob(A + "/animations/item/*.json"):
    n = os.path.basename(f).split(".")[0]
    files[f"animations/{n}.json"] = mini(json.loads(text(f)))
for f in glob.glob(A + "/animations/player/*.json"): files["player_animations/" + os.path.basename(f).split(".")[0] + ".json"] = mini(json.loads(text(f)))
for f in glob.glob(A + "/geo/entity/shell_casing/*.json"): files["geo/" + os.path.basename(f).split(".")[0] + ".json"] = mini(json.loads(text(f)))
refs = set()
def walk(o):
    if isinstance(o, dict): [walk(v) for v in o.values()]
    elif isinstance(o, list): [walk(v) for v in o]
    elif isinstance(o, str) and o.startswith("textures/"): refs.add(o)
walk(guns); walk(att)
refs |= {f"textures/gui/{n}.png" for n in ("ammo", "attachments4", "buttons", "craftnew", "blueprint-background-2", "crosshair", "pip_mask_square", "pip_mask", "pip_mask_round", "lockon", "glow_outline")}
refs |= {"textures/item/reticle.png", "textures/item/reticle4.png"}
refs |= {f"textures/effect/{n}.png" for n in ("flashes", "tracers2", "laser", "laser_muzzle", "launcher_muzzle", "explosion_new", "dirt3x3", "chem_trail", "blood", "blood2")}
for r in sorted(refs): tex(r)
sounds = json.loads(text(A + "/sounds.json"))
ev = {}
for k, v in sounds.items():
    f = v["sounds"][0]["name"].split(":")[-1]
    files[f"sounds/{f}.ogg"] = data(f"{A}/sounds/{f}.ogg")
    ev[k] = {"sounds": [f"{NS}:{f}"]}
files["sounds.json"] = mini(ev)

# ---- 图标 ----
missing = []
items = [(g["name"], "gun") for g in guns] + [(a["name"], "attachment") for a in att] + [(a["name"], "ammo") for a in ammo] + [(n, "misc") for n in MISC] + [(n, "block") for n in BLOCKS]
def flat(n):
    files[f"items/{n}.json"] = mini({"model": {"type": "model", "model": f"{NS}:item/{n}"}})
    # 图标和骨骼模型的贴图原来同名，图标放 icon 下
    files[f"models/item/{n}.json"] = mini({"parent": "minecraft:item/generated", "textures": {"layer0": f"{NS}:item/icon/{n}"}})
for n, kind in items:
    flat(n)
    for p in (f"{A}/textures/item/{n}.icon.png", f"图标/{n}.png", f"{A}/textures/item/{n}.png"):
        if os.path.exists(p) and (".icon" in p or "图标" in p or Image.open(p).size == (16, 16)):
            files[f"textures/item/icon/{n}.png"] = data(p); break
    else: missing.append(("block/" if kind == "block" else "item/") + n)
if missing: print(f'先画图标：cargo run --release -p geo --example icon -- "{A}" "{os.path.abspath("图标")}" ' + " ".join(missing))
for n in BLOCKS:
    files[f"blockstates/{n}.json"] = mini({"variants": {"": {"model": f"{NS}:block/{n}"}}})
    files[f"models/block/{n}.json"] = mini({"textures": {"particle": "minecraft:block/iron_block"}, "elements": []})

# ---- 文字 ----
zh, en = (json.loads(text(f"{A}/lang/{c}.json")) for c in ("zh_cn", "en_us"))
OWN = {"ammo50ae": ".50 AE", "grenade": "手榴弹", "workstation": "军火商工作台", "printer": "武器打印机", "spearblack": "长矛瞄准镜（黑）", "star15mod3receiver": "STAR-15 MOD3 全自动机匣"}
def name(n, l):
    for k in ("item", "block"):
        if f"{k}.pointblank.{n}" in l: return l[f"{k}.pointblank.{n}"]
rows, names_of = [], []
for n, kind in items:
    e = name(n, en) or n
    z = OWN.get(n) or name(n, zh) or e
    size = {"gun": 1, "attachment": 1, "ammo": 64, "misc": 64, "block": 64}[kind]
    if kind != "block": rows.append((n, size))
    names_of.append((("block" if kind == "block" else "item") + f".{NS}.{n}", z, e))
MORE = {"key.pointblank.draw_back": "拔出/收起背上的枪", "key.pointblank.draw_belt": "拔出/收起腰上的枪", "key.pointblack.interact": "使用可交互物", "message.pointblank.reload_requires_free_offhand": "腾出副手才能给这把武器换弹"}
for l, f in ((zh, "zh"), (en, "en")):
    t = {k: v for k, v in en.items() if k.startswith(("label.", "message.", "description.", "key."))}
    if f == "zh": t |= {k: v for k, v in zh.items() if k in t} | MORE
    t[f"itemGroup.{NS}.items"] = {"zh": "枪械", "en": "Guns"}[f]
    t[f"key.category.{NS}.main"] = "Point Blank"
    if f == "en": t |= {"key.pointblank.draw_back": "Draw/Holster Back Gun", "key.pointblank.draw_belt": "Draw/Holster Belt Gun"}
    # 说明文字拼一行用的（原模组在代码里拼）
    sep = {"zh": "、", "en": ", "}[f]
    t |= {"tooltip.pointblank.pair": "%s: %s", "tooltip.pointblank.none": "", "tooltip.pointblank.round": "§o  %s", "tooltip.pointblank.italic": "§o%s", "tooltip.pointblank.title": "%s:", "tooltip.pointblank.feature": "%s %s"}
    t |= {f"tooltip.pointblank.list{n}": "  " + sep.join(["%s"] * n) for n in range(1, 5)}
    t["pointblank.printing"] = {"zh": "武器打印机", "en": "Weapon Printer"}[f]
    t |= {k: {"zh": z, "en": e}[f] for k, z, e in names_of}
    files[f"lang/{dict(zh='zh_cn', en='en_us')[f]}.json"] = mini(t)
s = ["//! 枪械模组（Point Blank）的物品表：mods\\pointblank\\tools\\导出.py 生成，别手改。", "", "/// (名字, 一格最多几个)", "#[rustfmt::skip]", "pub const ITEMS: &[(&str, u8)] = &["]
s += [f"    ({json.dumps(n)}, {c})," for n, c in rows] + ["];", ""]
open(MOD + "/src/table.rs", "w", encoding="utf8", newline="\n").write("\n".join(s))

# ---- 打印机配方 ----
made, plain = {}, {}
for f in sorted(glob.glob(D + "/recipe/*.json")):
    r = json.loads(text(f)); n = os.path.basename(f)[:-5]
    if r["type"] == "pointblank:default":
        def what(i): return ("#" + i["tag"] if "tag" in i else i.get("item") or i["id"]).replace("minecraft:", "").replace("pointblank:", "")
        made[what(r["result"])] = dict(count=r["result"].get("count", 1), need=[[what(i), i.get("count", 1)] for i in r["ingredients"]])
    else: plain[n] = r
print("没有打印配方的：", [n for n, k in items if n not in made and k != "misc"])
os.makedirs(MOD + "/tables", exist_ok=True)
open(MOD + "/tables/guns.json", "wb").write(mini(dict(guns=guns, attachments=att, ammo=ammo, display=shown)))
open(MOD + "/tables/recipes.json", "wb").write(mini(made))

# ---- 普通配方（换成 26.3 的写法）、掉落表、标签 ----
def one(i):
    if isinstance(i, list): return [one(x) for x in i]
    if isinstance(i, str): return i
    return "#" + i["tag"].replace("forge:", "c:") if "tag" in i else i.get("item") or i["id"]
out = {f"assets/{NS}/{k}": v for k, v in files.items()}
for n, r in plain.items():
    r = dict(r)
    if "key" in r: r["key"] = {k: one(v) for k, v in r["key"].items()}
    if "ingredients" in r: r["ingredients"] = [one(v) for v in r["ingredients"]]
    if "ingredient" in r: r["ingredient"] = one(r["ingredient"])
    if isinstance(r["result"], str): r["result"] = {"id": r["result"]}
    if "item" in r["result"]: r["result"]["id"] = r["result"].pop("item")
    out[f"data/{NS}/recipe/{n}.json"] = json.dumps(r, indent=1).encode()
for n in BLOCKS:
    pool = {"rolls": 1, "entries": [{"type": "minecraft:item", "name": f"{NS}:{n}"}], "conditions": [{"condition": "minecraft:survives_explosion"}]}
    out[f"data/{NS}/loot_table/blocks/{n}.json"] = json.dumps({"type": "minecraft:block", "pools": [pool]}, indent=1).encode()
out["data/minecraft/tags/block/mineable/pickaxe.json"] = json.dumps({"values": [f"{NS}:{n}" for n in BLOCKS]}, indent=1).encode()
for d in ("assets", "data"): shutil.rmtree(f"{MOD}/{d}", ignore_errors=True)
for k, v in out.items():
    os.makedirs(os.path.dirname(f"{MOD}/{k}"), exist_ok=True)
    open(f"{MOD}/{k}", "wb").write(v)
with open(f"{MOD}/src/resources.in", "w", encoding="utf8", newline="\n") as f:
    f.write("[\n" + "".join(f'    ("{k}", include_bytes!("../{k}")),\n' for k in sorted(out)) + "]\n")
print("枪", len(guns), "配件", len(att), "弹药", len(ammo), "文件", len(out), "配方", sorted(plain))
