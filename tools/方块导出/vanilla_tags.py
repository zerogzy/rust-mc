# 从本机的 26.3 原版 jar 导出原版方块标签、物品标签的原样写法（直接成员和 #引用，不展开），
# 生成 crates/world/data/vanilla_tags.json（openspec 变更 mod-registry，design.md D9）。
# 用法：python vanilla_tags.py <26.3.jar> <输出的 json>；由 导出.sh 调用。
#
# 输出：{"block": {"<路径>": {"replace": bool, "values": [条目, ...]}}, "item": {...}}，路径是 tags/block/ 下面去掉
# .json 的相对路径（命名空间都是 minecraft）；条目照原样：字符串，或者 {"id": ..., "required": ...}。
import sys, json, zipfile, re
jar, out = sys.argv[1:3]
z = zipfile.ZipFile(jar)
res = {"block": {}, "item": {}}
for n in sorted(z.namelist()):
    m = re.fullmatch(r"data/minecraft/tags/(block|item)/(.+)\.json", n)
    if not m:
        continue
    j = json.loads(z.read(n).decode("utf-8-sig"))
    res[m[1]][m[2]] = {"replace": bool(j.get("replace", False)), "values": j.get("values", [])}
with open(out, "w", encoding="utf-8", newline="\n") as f:
    json.dump(res, f, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
    f.write("\n")
print(f"方块标签 {len(res['block'])} 个，物品标签 {len(res['item'])} 个 → {out}")
