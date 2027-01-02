"""资源审查场景测试，只使用临时构造的原版 jar 和叠加包。"""

import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
import zipfile


SCRIPT = Path(__file__).resolve().with_name("审查资源.py")
TARGET = SCRIPT.parents[2] / "target"


def write_bin(path, entries):
    """按 assets 的小端格式写入扁平资源包。"""
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("wb") as f:
        f.write(struct.pack("<H", len(entries)))
        for name, body in entries.items():
            key = name.encode("utf-8")
            f.write(struct.pack("<H", len(key)))
            f.write(key)
            f.write(struct.pack("<I", len(body)))
            f.write(body)


class ResourceAuditTests(unittest.TestCase):
    def setUp(self):
        TARGET.mkdir(exist_ok=True)
        temp = tempfile.TemporaryDirectory(prefix="rmc-test-", dir=TARGET)
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.data = self.root / "data"
        self.data.mkdir()
        self.names = self.root / "names.txt"
        self.out = self.root / "out"
        self.jar = (
            self.root / "horizon-tools" / "minecraft-26.3"
            / "versions" / "26.3" / "26.3.jar"
        )
        self.jar.parent.mkdir(parents=True)
        with zipfile.ZipFile(self.jar, "w") as jar:
            jar.writestr(
                "assets/minecraft/items/probe.json",
                b'{"model":{"type":"minecraft:empty"}}',
            )

    def run_audit(self, names, *, tech=None, extra=()):
        self.names.write_bytes(names.encode("utf-8"))
        env = os.environ.copy()
        env["USERPROFILE"] = str(self.root)
        env["AUDIT_DATA"] = str(self.data)
        env.pop("AUDIT_TECH", None)
        env.pop("AUDIT_EXTRA", None)
        if tech is not None:
            env["AUDIT_TECH"] = str(tech)
        if extra:
            # 审查器在所有平台上都用分号分隔额外包。
            env["AUDIT_EXTRA"] = ";".join(map(str, extra))
        return subprocess.run(
            [
                sys.executable, "-I", "-B", "-X", "utf8",
                str(SCRIPT), str(self.names), str(self.out),
            ],
            cwd=self.root,
            env=env,
            capture_output=True,
            encoding="utf-8",
            timeout=30,
        )

    def read_report(self, result):
        diagnostics = f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        self.assertEqual(result.returncode, 0, diagnostics)
        report = self.out / "静态检查.txt"
        self.assertTrue(report.is_file(), diagnostics)
        return report.read_text(encoding="utf-8")

    def assert_section(self, report, category, expected):
        # 只检查对应类别下的明细，避免其他类别或标题里的来源误命中。
        prefix = f"## {category}："
        sections = [
            section for section in report.split("\n\n")
            if section.startswith(prefix)
        ]
        self.assertEqual(len(sections), 1, report)
        header, *rows = sections[0].splitlines()
        self.assertTrue(header.startswith(f"{prefix}{len(expected)} 条"), report)
        self.assertCountEqual([row.strip() for row in rows], expected, report)

    # mod-resource-audit / 审查叠加资源 / 只装内置包
    def test_builtin_only(self):
        write_bin(self.data / "tech.bin", {"items/probe.json": b'{"model":'})
        (self.data / "map.bin").write_bytes(b"\xff")

        result = self.run_audit("i probe\n")
        report = self.read_report(result)
        self.assert_section(report, "items 定义解析失败", ["[科技模组] probe"])

    # mod-resource-audit / 审查叠加资源 / 依次追加同名包
    def test_same_named_extra_bins_in_order(self):
        key = "blockstates/probe.json"
        tech = self.root / "replacement.bin"
        first = self.root / "z" / "demo.bin"
        second = self.root / "a" / "demo.bin"
        write_bin(tech, {key: b'{"variants":{"":{"model":"block/base"}}}'})
        write_bin(first, {key: b'{"variants":{"":{"model":"block/first"}}}'})
        write_bin(second, {key: b'{"variants":'})

        result = self.run_audit("b probe\n", tech=tech, extra=(first, second))
        report = self.read_report(result)
        self.assert_section(
            report,
            "叠加包同名文件互相覆盖（模组命名空间被压平）",
            [f"[科技模组→demo] {key}", f"[demo→demo#2] {key}"],
        )
        self.assert_section(report, "blockstates 解析失败", ["[demo#2] probe"])

    # mod-resource-audit / 审查叠加资源 / 缺少显式输入
    def test_missing_explicit_input(self):
        write_bin(self.data / "tech.bin", {"items/probe.json": b'{"model":{}}'})
        absent = self.root / "absent.bin"

        result = self.run_audit("i probe\n", extra=(absent,))
        diagnostics = f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        self.assertNotEqual(result.returncode, 0, diagnostics)
        self.assertIn("absent.bin", diagnostics)


if __name__ == "__main__":
    unittest.main()
