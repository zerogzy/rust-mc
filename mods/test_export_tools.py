import os
import runpy
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch


EXPORTERS = ("sophisticatedbackpacks", "warbornrenewed", "pointblank",
             "refurbished_furniture", "cc_system_devices", "kaleidoscope_tavern", "butchercraft")


class ExportToolsTest(unittest.TestCase):
    def test_link_resolves_before_cleanup(self):
        # Windows 普通用户不能创建文件符号链接。模拟链接解析结果，在切换目录前就停下。
        class ReachedDirectory(Exception):
            pass

        mods = Path(__file__).resolve().parent
        for owner in EXPORTERS:
            with self.subTest(owner=owner):
                entry = mods / owner / "tools" / "导出.py"
                actual = mods / "真实位置" / owner / "tools"
                with patch.object(sys, "argv", [str(entry), "."]), \
                        patch("os.path.realpath", return_value=str(actual / entry.name)), \
                        patch("os.chdir", side_effect=ReachedDirectory) as change_dir:
                    with self.assertRaises(ReachedDirectory):
                        runpy.run_path(str(entry))
                    change_dir.assert_called_once_with(str(actual))

    def test_detached_exporter_refuses_to_clean(self):
        mods = Path(__file__).resolve().parent
        with tempfile.TemporaryDirectory(prefix=f"rmc-test-{os.getpid()}-") as tmp:
            parent = Path(tmp)
            marker = parent / "assets" / "保留"
            marker.parent.mkdir()
            marker.write_bytes(b"keep")
            (parent / "Cargo.toml").write_text('[package]\nname = "other"\n', encoding="utf-8")
            copy = parent / "tools" / "导出.py"
            copy.parent.mkdir()
            for owner in EXPORTERS:
                with self.subTest(owner=owner):
                    shutil.copyfile(mods / owner / "tools" / copy.name, copy)
                    result = subprocess.run([sys.executable, "-I", "-B", "-X", "utf8", copy, "."],
                                            cwd=parent, capture_output=True, encoding="utf-8")
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn("导出脚本不在 " + owner, result.stderr)
                    self.assertEqual(marker.read_bytes(), b"keep")

    # mod-export-tools / 单包工具随模组交付 / 独立维护的导出入口
    def test_export_tools(self):
        mods = Path(__file__).resolve().parent
        entries = (
            ("sophisticatedbackpacks", "背包导出", "导出.py"),
            ("warbornrenewed", "WarBorn导出", "导出.py 抽表.py 生成表.py 护甲表.json"),
            ("pointblank", "枪械导出", "导出.py"),
            ("refurbished_furniture", "家具导出", "导出.py"),
            ("cc_system_devices", "电脑导出", "导出.py"),
            ("kaleidoscope_tavern", "酒馆导出", "导出.py"),
            ("butchercraft", "屠宰导出", "导出.py"),
            ("farmers_dislikes", "农夫导出", "模型.py"),
            ("real_earth", "地图", "打包.py"),
        )
        for mod, old, files in entries:
            with self.subTest(mod=mod):
                for name in files.split():
                    path = mods / mod / "tools" / name
                    self.assertTrue(path.is_file(), path)
                legacy = mods.parent / "tools" / old
                self.assertFalse(legacy.exists(), legacy)

        icons = mods / "pointblank" / "tools" / "图标"
        self.assertEqual(sum(p.is_file() for p in icons.glob("*.png")), 78)


if __name__ == "__main__":
    unittest.main()
