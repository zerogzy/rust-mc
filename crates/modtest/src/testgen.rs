//! 测试模组 `rmc_test_g`（openspec 变更 mod-worldgen，design.md D8）和现场拼它的 jar 的 [`Pack`]。
//!
//! - 方块（各有同名方块物品）：`ore`、`marker`、`pillar`，都是没有属性的整格方块；
//! - 地物类型 `rmc_test_g:marker`：在原点放一个 `marker`，不看原来是什么（数个数和高度用）。没有配置；
//! - 地物类型 `rmc_test_g:pillar`：从地面上第一格（`height`）起往上立 `height` 格，柱顶那一层再往 −x 方向横伸 `arm` 格
//!   （x−1 到 x−arm）。原点的 y 不用。配置：`height`（整数）、`arm`（整数，默认 0）、`only`（可选，`[区块x, 区块z]`：只在原点
//!   落在这个区块里时放）；
//! - 实体类型 `critter`（属性取动物的默认值），没有登记群系修改器类型。
//!
//! 注册表一个进程只能装一次：用这个模组的测试二进制先调 [`install`]，再用 [`build`] 按各自的 jar 建地物表和生成名单。

use modapi::serde_json::{self, Value};
use modapi::{Feature, FeatureLookup, RandomSource, WorldGenLevel};
use sim::behavior::Plain;
use sim::hooks::{Built, Env, ModDef, Registrar, build_all_in};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use world::BlockId;
use world::blocks::{BlockProps, ItemProps};

pub static MOD: ModDef = ModDef { id: "rmc_test_g", deps: &[], init };

struct Marker(BlockId);

impl Feature for Marker {
    fn place(&self, level: &mut WorldGenLevel, _random: &mut RandomSource, origin: glam::IVec3) -> bool {
        level.set_block(origin, self.0)
    }
}

struct Pillar {
    id: BlockId,
    height: i32,
    arm: i32,
    only: Option<(i32, i32)>,
}

impl Feature for Pillar {
    fn place(&self, level: &mut WorldGenLevel, _random: &mut RandomSource, o: glam::IVec3) -> bool {
        if self.only.is_some_and(|c| c != (o.x >> 4, o.z >> 4)) {
            return false;
        }
        let y0 = level.height(o.x, o.z);
        for k in 0..self.height {
            level.set_block(glam::IVec3::new(o.x, y0 + k, o.z), self.id);
        }
        for dx in 1..=self.arm {
            level.set_block(glam::IVec3::new(o.x - dx, y0 + self.height - 1, o.z), self.id);
        }
        true
    }
}

fn marker(_: &Value, l: &FeatureLookup) -> Result<Box<dyn Feature>, String> {
    Ok(Box::new(Marker(l.block_state(&"rmc_test_g:marker".into())?)))
}

fn pillar(v: &Value, l: &FeatureLookup) -> Result<Box<dyn Feature>, String> {
    let int = |v: &Value| v.as_i64().map(|n| n as i32);
    let only = v.get("only").and_then(|o| Some((int(o.get(0)?)?, int(o.get(1)?)?)));
    let height = v.get("height").and_then(int).ok_or("pillar 没有 height")?;
    Ok(Box::new(Pillar { id: l.block_state(&"rmc_test_g:pillar".into())?, height, arm: v.get("arm").and_then(int).unwrap_or(0), only }))
}

fn init(r: &mut Registrar) {
    for n in ["ore", "marker", "pillar"] {
        let b = r.block(n, BlockProps::of().strength(3.0, 3.0), Plain);
        r.block_item(b, ItemProps::of());
    }
    r.feature_type("marker", marker);
    r.feature_type("pillar", pillar);
    use sim::mob::types::{AttributeSupplier, EntityClass, EntityTypeBuilder, MobCategory};
    let critter = r.entity_type("critter", EntityTypeBuilder::of(EntityClass::animal(), MobCategory::Creature).sized(0.4, 0.95));
    r.entity_attributes(critter, AttributeSupplier::animal());
    r.resources_from_jar("1.0");
}

/// 装上 `rmc_test_a`、`rmc_test_b`、`rmc_test_g` 的注册表（一个进程只装一次，再调什么也不做）。每个测试先调它。
pub fn install() {
    crate::install_test_mods_with(&[&MOD]);
}

/// 用同一组模组和给的 jar 建一份（不装全局）：`worldgen` 是地物表，`spawns` 是生成名单。方块编号和装上的注册表一样。
pub fn build(jars: &modjar::Jars) -> Built {
    install();
    let rules = crate::RulesDir::new();
    build_all_in(&[&crate::TEST_A, &crate::TEST_B, &MOD], &Env { rules_dir: rules.path().to_path_buf() }, jars).unwrap_or_else(|e| panic!("启动应成功，结果失败：{e}"))
}

/// 现场拼的 `rmc_test_g` 的 jar，在系统临时目录的 `rmc-test-<进程号>-<序号>-pack` 里，丢掉时删掉。
/// [`Self::jars`] 返回的表开着 jar 文件：要先丢掉它，再丢掉 `Pack`。
pub struct Pack {
    dir: PathBuf,
    files: Vec<(String, Vec<u8>)>,
}

impl Default for Pack {
    fn default() -> Self {
        Self::new()
    }
}

impl Pack {
    pub fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("rmc-test-{}-{}-pack", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建临时目录");
        Self { dir, files: Vec::new() }
    }

    /// jar 里的一个文件（条目名, 内容）。
    pub fn file(mut self, name: &str, body: impl AsRef<[u8]>) -> Self {
        self.files.push((name.to_string(), body.as_ref().to_vec()));
        self
    }

    fn data(self, dir: &str, name: &str, v: Value) -> Self {
        self.file(&format!("data/rmc_test_g/{dir}/{name}.json"), serde_json::to_vec_pretty(&v).unwrap())
    }

    /// `data/rmc_test_g/worldgen/feature/<name>.json`。
    pub fn feature(self, name: &str, v: Value) -> Self {
        self.data("worldgen/feature", name, v)
    }

    /// `data/rmc_test_g/worldgen/placed_feature/<name>.json`：`{"feature": feature, "placement": placement}`。
    pub fn placed(self, name: &str, feature: Value, placement: Value) -> Self {
        self.data("worldgen/placed_feature", name, serde_json::json!({ "feature": feature, "placement": placement }))
    }

    /// `data/rmc_test_g/neoforge/biome_modifier/<name>.json`。
    pub fn modifier(self, name: &str, v: Value) -> Self {
        self.data("neoforge/biome_modifier", name, v)
    }

    /// 修改器 `neoforge:add_features`：把放置地物 `placed` 加到群系 `biomes` 的步骤 `step`。文件名是 `<name>`。
    pub fn add_features(self, name: &str, biomes: &str, placed: &str, step: &str) -> Self {
        self.modifier(name, serde_json::json!({ "type": "neoforge:add_features", "biomes": biomes, "features": placed, "step": step }))
    }

    /// 写出 jar，返回它的路径。
    pub fn write(&self) -> PathBuf {
        use std::io::Write;
        let path = self.dir.join("rmc-test-g.jar");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).expect("建测试 jar"));
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let toml = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_g\"\nversion=\"1.0\"\n";
        z.start_file("META-INF/neoforge.mods.toml", opt).expect("写 zip 条目");
        z.write_all(toml.as_bytes()).expect("写 zip 条目");
        for (name, body) in &self.files {
            z.start_file(name.as_str(), opt).expect("写 zip 条目");
            z.write_all(body).expect("写 zip 条目");
        }
        z.finish().expect("写完 zip");
        path
    }

    /// 写出 jar，扫成 jar 表。
    pub fn jars(&self) -> modjar::Jars {
        self.write();
        let j = modjar::Jars::scan(&self.dir).unwrap_or_else(|e| panic!("扫测试 jar 失败：{e}"));
        assert!(j.by_mod("rmc_test_g").is_some(), "应认出测试模组 rmc_test_g 的 jar");
        j
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// 写 jar、扫描、[`build`] 一步做完；jar 用完就关。
    pub fn build(&self) -> Built {
        build(&self.jars())
    }
}

impl Drop for Pack {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
