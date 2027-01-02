import unittest
from pathlib import Path


class ExportToolsTest(unittest.TestCase):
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
