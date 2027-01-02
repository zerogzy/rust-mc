import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


class ArmorExportTest(unittest.TestCase):
    # mod-export-tools / 单包工具随模组交付 / 在别处生成护甲表
    def test_export_from_another_directory(self):
        source = Path(__file__).resolve().parent
        workspace = source.parents[2]
        (workspace / "target").mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="rmc-test-", dir=workspace / "target") as tmp:
            # 只运行副本，连旧脚本按调用目录回退两级也留在临时目录内。
            mod = Path(tmp) / "mods" / "warbornrenewed"
            tools = mod / "tools"
            caller = Path(tmp) / "work" / "caller"
            tools.mkdir(parents=True)
            (mod / "src").mkdir()
            (caller / "input").mkdir(parents=True)
            for name in ("抽表.py", "生成表.py"):
                shutil.copyfile(source / name, tools / name)

            definition = Path("input") / "WarbornArmorSets.java"
            (caller / definition).write_text(
                '.helmet(piece -> piece.registryName("test-helm")\n'
                '                .material(ModArmorMaterials.KEVLAR)\n'
                '                .model("warbornrenewed:geo/test.geo.json")\n'
                '                .texture("warbornrenewed:textures/test.png")\n'
                '                .rarity(Rarity.RARE)\n'
                '            )\n',
                encoding="utf-8",
            )
            # 调用目录放一张空表，误读它就生成不出测试护甲。
            sentinel = caller / "护甲表.json"
            sentinel.write_bytes(b"[]\n")
            table = mod / "src" / "table.rs"
            before = "// 表前\npub const OTHER: u8 = 7;\n"
            after = "\n// 表后\npub const END: u8 = 9;\n"
            header = "pub const PIECES: &[Piece] = &[\n"
            table.write_text(before + header + "    OLD,\n];" + after, encoding="utf-8")

            python = [sys.executable, "-I", "-B", "-X", "utf8"]
            subprocess.run(python + [tools / "抽表.py", definition], cwd=caller, check=True)
            armor = json.loads((tools / "护甲表.json").read_text(encoding="utf-8"))
            self.assertEqual([(p["name"], p["kind"]) for p in armor], [("test-helm", "helmet")])
            self.assertEqual(sentinel.read_bytes(), b"[]\n")

            subprocess.run(python + [tools / "生成表.py"], cwd=caller, check=True)
            self.assertEqual(sentinel.read_bytes(), b"[]\n")
            piece = (
                '    Piece { name: "test_helm", slot: 3, mat: 1, geo: "test", tex: "test", '
                'anim: None, vision: 0, rarity: 2, attrs: &[] },\n'
            )
            self.assertEqual(table.read_text(encoding="utf-8"), before + header + piece + "];" + after)


if __name__ == "__main__":
    unittest.main()
