"""导出 NeoForge 26.3 自己的几句话 crates/client/data/neoforge_lang.json：进不去服务器时，引擎照它的键说原因。

用法：python tools/模组接口/neoforge_lang.py <NeoForge 源码目录>

取 `src/main/resources/assets/neoforge/lang/` 里每种语言的 KEYS，写成 {语言: {键: 文字}}。引擎多用了哪句就加进 KEYS 再跑一遍；
`crates/client/src/gui/mod.rs` 的测试里也有一份 KEYS，一起加，它查每种语言都有话说。
"""
import json
import sys
from pathlib import Path

FAILURE = "neoforge.network.negotiation.failure."
KEYS = [
    "neoforge.network.feature_flags.entry_mismatch",
    "neoforge.network.registries.sync.missing",
    "neoforge.network.registries.sync.server-with-unknown-keys",
    "neoforge.network.registries.sync.failed",
    FAILURE + "mod",
    FAILURE + "missing.client.server",
    FAILURE + "missing.server.client",
    FAILURE + "flow.client.missing",
    FAILURE + "flow.server.missing",
    FAILURE + "flow.client.mismatch",
    FAILURE + "flow.server.mismatch",
    FAILURE + "version.mismatch",
]

if len(sys.argv) != 2:
    sys.exit("用法：python tools/模组接口/neoforge_lang.py <NeoForge 源码目录>")
files = sorted((Path(sys.argv[1]) / "src/main/resources/assets/neoforge/lang").glob("*.json"))
if not any(f.stem == "en_us" for f in files):
    sys.exit(f"{sys.argv[1]} 里没有 NeoForge 的语言文件")

out = {}
for f in files:
    words = json.loads(f.read_text(encoding="utf-8"))
    out[f.stem] = {k: words[k] for k in KEYS if k in words}
    lost = [k for k in KEYS if k not in words]
    # 别的语言缺的，游戏里用英文的
    if lost and f.stem == "en_us":
        sys.exit(f"en_us 里没有 {lost}")

to = Path(__file__).resolve().parents[2] / "crates/client/data/neoforge_lang.json"
to.write_text(json.dumps(out, ensure_ascii=False, indent=1) + "\n", encoding="utf-8", newline="\n")
print(f"{len(out)} 种语言，写进 {to}")
