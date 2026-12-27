//! 环境宏。照 Iris 82c5f0ad net/irisshaders/iris/{gl/shader/StandardMacros,shaderpack/IrisDefines}.java 的 Vulkan 那一支。
//! 改动：不给 `MC_GL_EXT_*` 一类的扩展宏，那是 shaderc 认得的扩展，这里的翻译器不认。

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    Linux,
    Mac,
}

/// 包看得到的环境。
#[derive(Clone, Debug, PartialEq)]
pub struct Env {
    /// 26.3 是 `[26, 3, 0]`，宏 `MC_VERSION` 是 260300
    pub mc_version: [u32; 3],
    pub os: Os,
    /// 显卡厂商和驱动名，决定 `MC_GL_VENDOR_*`、`MC_GL_RENDERER_*`
    pub vendor: String,
    pub renderer: String,
    /// 有没有远景：`DISTANT_HORIZONS`
    pub distant_horizons: bool,
    pub mipmap_level: u32,
    /// 顶点、片元着色器能不能写图像和缓冲：`CUSTOM_IMAGES`、`SSBO`
    pub storage: bool,
    /// 群系 id（`minecraft:plains`）按编号排，给 `BIOME_*`
    pub biomes: Vec<String>,
}

/// 原版 26.3 `net.minecraft.world.level.biome.Biomes` 登记的次序。
const BIOMES: &str = "the_void plains sunflower_plains snowy_plains ice_spikes desert swamp mangrove_swamp forest \
    flower_forest birch_forest dappled_forest dark_forest pale_garden old_growth_birch_forest old_growth_pine_taiga \
    old_growth_spruce_taiga taiga snowy_taiga savanna savanna_plateau windswept_hills windswept_gravelly_hills \
    windswept_forest windswept_savanna jungle sparse_jungle bamboo_jungle badlands eroded_badlands wooded_badlands \
    meadow cherry_grove grove snowy_slopes frozen_peaks jagged_peaks stony_peaks river frozen_river beach snowy_beach \
    stony_shore warm_ocean lukewarm_ocean deep_lukewarm_ocean ocean deep_ocean cold_ocean deep_cold_ocean frozen_ocean \
    deep_frozen_ocean mushroom_fields dripstone_caves lush_caves deep_dark sulfur_caves nether_wastes warped_forest \
    crimson_forest soul_sand_valley basalt_deltas the_end end_highlands end_midlands small_end_islands end_barrens";

/// 群系分类，编号是下标（BiomeCategories.java）。
pub const BIOME_CATEGORIES: &[&str] = &[
    "NONE", "TAIGA", "EXTREME_HILLS", "JUNGLE", "MESA", "PLAINS", "SAVANNA", "ICY", "THE_END", "BEACH", "FOREST", "OCEAN", "DESERT",
    "RIVER", "SWAMP", "MUSHROOM", "NETHER", "MOUNTAIN", "UNDERGROUND",
];

/// 渲染阶段，`renderStage` 的值是下标（WorldRenderingPhase.java）。
pub const RENDER_STAGES: &[&str] = &[
    "NONE", "SKY", "SUNSET", "CUSTOM_SKY", "SUN", "MOON", "STARS", "VOID", "TERRAIN_SOLID", "TERRAIN_CUTOUT_MIPPED", "TERRAIN_CUTOUT",
    "ENTITIES", "BLOCK_ENTITIES", "DESTROY", "OUTLINE", "DEBUG", "HAND_SOLID", "TERRAIN_TRANSLUCENT", "TRIPWIRE", "PARTICLES", "CLOUDS",
    "RAIN_SNOW", "WORLD_BORDER", "HAND_TRANSLUCENT",
];

/// 远景的材质，`dhMaterialId` 的值是下标。
pub const DH_BLOCKS: &[&str] = &[
    "UNKNOWN", "LEAVES", "STONE", "WOOD", "METAL", "DIRT", "LAVA", "DEEPSLATE", "SNOW", "SAND", "TERRACOTTA", "NETHER_STONE", "WATER",
    "GRASS", "AIR", "ILLUMINATED",
];

/// Iris 认得的特性，和翻译器支不支持；显卡支不支持另看 [`Env::supports`]。
pub const FEATURES: &[(&str, bool)] = &[
    ("SEPARATE_HARDWARE_SAMPLERS", true),
    ("HIGHER_SHADOWCOLOR", true),
    ("CUSTOM_IMAGES", true),
    ("PER_BUFFER_BLENDING", true),
    ("COMPUTE_SHADERS", true),
    ("TESSELLATION_SHADERS", false),
    ("ENTITY_TRANSLUCENT", true),
    ("REVERSED_CULLING", true),
    ("BLOCK_EMISSION_ATTRIBUTE", true),
    ("CAN_DISABLE_WEATHER", true),
    ("SSBO", true),
    ("FADE_VARIABLE", true),
    ("TEXTURE_FILTERING", true),
];

impl Default for Env {
    /// Windows、NVIDIA、26.3、有远景、4 级 mipmap、原版的群系表。
    fn default() -> Self {
        Env {
            mc_version: [26, 3, 0],
            os: Os::Windows,
            vendor: "NVIDIA".into(),
            renderer: "NVIDIA".into(),
            distant_horizons: true,
            mipmap_level: 4,
            storage: true,
            biomes: BIOMES.split_whitespace().map(|b| format!("minecraft:{b}")).collect(),
        }
    }
}

impl Env {
    /// [`FEATURES`] 里的一项这块显卡能不能用。
    pub fn supports(&self, f: &(&str, bool)) -> bool {
        f.1 && (self.storage || !["CUSTOM_IMAGES", "SSBO"].contains(&f.0))
    }

    /// 全部环境宏，没有值的给空串。
    pub fn defines(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        let mut def = |k: &str, v: String| out.push((k.to_string(), v));
        let [a, b, c] = self.mc_version;
        def("MC_VERSION", (a * 10000 + b * 100 + c).to_string());
        def("MC_MIPMAP_LEVEL", self.mipmap_level.to_string());
        def("IRIS_VERSION", "11204".into());
        def("MC_GL_VERSION", "0".into());
        def("MC_GLSL_VERSION", "450".into());
        def("IRIS_VULKAN", String::new());
        let os = match self.os {
            Os::Windows => "MC_OS_WINDOWS",
            Os::Linux => "MC_OS_LINUX",
            Os::Mac => "MC_OS_MAC_VK",
        };
        def(os, String::new());
        let pick = |s: &str, table: &[(&str, &'static str)]| {
            let s = s.to_lowercase();
            table.iter().find(|(p, _)| s.starts_with(p)).map_or("OTHER", |x| x.1)
        };
        let vendor = [("ati", "ATI"), ("intel", "INTEL"), ("nvidia", "NVIDIA"), ("amd", "AMD"), ("x.org", "XORG")];
        def(&format!("MC_GL_VENDOR_{}", pick(&self.vendor, &vendor)), String::new());
        let renderer = [
            ("amd", "RADEON"),
            ("ati", "RADEON"),
            ("radeon", "RADEON"),
            ("gallium", "GALLIUM"),
            ("intel", "INTEL"),
            ("geforce", "GEFORCE"),
            ("nvidia", "GEFORCE"),
            ("quadro", "QUADRO"),
            ("nvs", "QUADRO"),
            ("mesa", "MESA"),
            ("apple", "APPLE"),
        ];
        def(&format!("MC_GL_RENDERER_{}", pick(&self.renderer, &renderer)), String::new());
        for k in ["IS_IRIS", "IRIS_REQUIRES_SEPARATE_ENTITY_DRAWS", "IRIS_HAS_TRANSLUCENCY_SORTING", "IRIS_INLINE_GLINT"] {
            def(k, String::new());
        }
        def("MAX_COLOR_BUFFERS", "32".into());
        def("IRIS_TAG_SUPPORT", "2".into());
        if self.distant_horizons {
            def("DISTANT_HORIZONS", String::new());
            def("DISTANT_HORIZONS_TEXTURES", String::new());
        }
        def("MC_NORMAL_MAP", String::new());
        def("MC_SPECULAR_MAP", String::new());
        def("MC_RENDER_QUALITY", "1.0".into());
        def("MC_SHADOW_QUALITY", "1.0".into());
        def("MC_HAND_DEPTH", "0.125".into());
        for (prefix, names) in [("DH_BLOCK_", DH_BLOCKS), ("MC_RENDER_STAGE_", RENDER_STAGES), ("CAT_", BIOME_CATEGORIES), ("PPT_", &["NONE", "RAIN", "SNOW"])] {
            for (i, n) in names.iter().enumerate() {
                def(&format!("{prefix}{n}"), i.to_string());
            }
        }
        for (i, b) in self.biomes.iter().enumerate() {
            let path = b.split_once(':').map_or(b.as_str(), |x| x.1);
            def(&format!("BIOME_{}", path.to_uppercase()), i.to_string());
        }
        out
    }
}
