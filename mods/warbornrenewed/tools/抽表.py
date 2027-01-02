# 从 WarbornArmorSets.java 抽出每件护甲的数据（导出.py 用）。
import re, sys, json
from pathlib import Path
src = open(sys.argv[1], encoding="utf8").read()
out = []
for m in re.finditer(r"\.(helmet|chestplate|leggings|boots)\(\s*piece -> (.*?)\n            \)", src, re.S):
    kind, body = m.group(1), m.group(2)
    g = lambda p: (re.search(p, body) or [None, None])[1]
    attrs = []
    for a in re.finditer(r"bulletResistance\(([\d.]+)\)|ArmorAttributeSpec\.(\w+)\(([-\d.]+)\)", body):
        attrs.append(["bullet_resistance", float(a[1])] if a[1] else [a[2], float(a[3])])
    out.append(dict(name=g(r'registryName\("([^"]+)"'), kind=kind, mat=g(r"ModArmorMaterials\.(\w+)"),
        model=g(r'model\("warbornrenewed:geo/([^"]+)\.geo\.json"'), tex=g(r'texture\("warbornrenewed:textures/([^"]+)\.png"'),
        anim=g(r'animation\("warbornrenewed:animations/([^"]+)\.animation\.json"'), shader=g(r'nvgShader\("warbornrenewed:shaders/post/([^"]+)\.json"'),
        rarity=g(r"Rarity\.(\w+)"), nvg="withNVG()" in body, bones=g(r"bones\(bones -> ([^\n]+)\)\n"), attrs=attrs))
with Path(__file__).resolve().with_name("护甲表.json").open("w", encoding="utf8") as f:
    json.dump(out, f, ensure_ascii=False, indent=0)
print(len(out))
for o in out: print(o["name"], o["kind"], o["mat"], o["model"], o["tex"], o["anim"], o["shader"], o["rarity"], o["attrs"])
