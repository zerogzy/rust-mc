// 照抄原版 26.3 net/minecraft/world/level/levelgen/{NoiseGeneratorSettings,NoiseRouter}.java 的字段；without_caves 是本项目的（design.md D7）

use std::sync::Arc;

use crate::density::{BinaryOp, DensityFunction, Function};
use crate::material::MaterialRule;
use crate::{BlockState, Error};

#[derive(Clone, Debug)]
pub struct NoiseRouter {
    pub(crate) functions: [Function; 8],
}

impl NoiseRouter {
    pub const NAMES: [&'static str; 8] = ["temperature", "vegetation", "continents", "erosion", "depth", "ridges", "chunk_surface_level", "final_density"];

    pub(crate) fn new(functions: [Function; 8]) -> Self {
        Self { functions }
    }

    pub fn get(&self, name: &str) -> Option<&Arc<DensityFunction>> {
        Self::NAMES.iter().position(|n| *n == name).map(|i| &self.functions[i])
    }

    /// 群系用的六项：温度、湿度、大陆性、侵蚀度、深度、怪异度。
    pub(crate) fn climate(&self) -> &[Function] {
        &self.functions[..6]
    }

    pub(crate) fn chunk_surface_level(&self) -> &Function {
        &self.functions[6]
    }

    pub(crate) fn final_density(&self) -> &Function {
        &self.functions[7]
    }
}

/// 噪声设置（`noise_settings/*.json`）里本 crate 用到的部分。含水层不做，见 design.md D6。
#[derive(Clone, Debug)]
pub struct NoiseGeneratorSettings {
    pub min_y: i32,
    pub height: i32,
    pub sea_level: i32,
    pub default_block: BlockState,
    pub default_fluid: BlockState,
    pub noise_router: NoiseRouter,
    pub material_rule: Arc<MaterialRule>,
    pub legacy_random_source: bool,
    /// 适合出生的气候，找出生区块用。
    pub spawn_target: Vec<crate::SpawnTargetPoint>,
}

impl NoiseGeneratorSettings {
    /// 底层取法：去掉奶酪洞、意面洞、洞口和面条洞，地下是实心的。
    ///
    /// 只认主世界 `final_density` 的样子，该去的两处各要恰好一处，否则返回错误，免得悄悄给出带洞的地形。
    pub fn without_caves(&self) -> Result<Self, Error> {
        let top = self.noise_router.final_density();
        let top = if let DensityFunction::Reference { function, .. } = &**top { function } else { top };
        let (mut caves, mut noodles) = (0, 0);
        let solid = remove_caves(top, &mut caves, &mut noodles);
        if (caves, noodles) != (1, 1) {
            return Err(Error(format!("final_density 不是认识的样子：洞穴的分支有 {caves} 处、面条洞有 {noodles} 处，应该各 1 处")));
        }
        let mut out = self.clone();
        out.noise_router.functions[7] = solid;
        Ok(out)
    }
}

fn remove_caves(function: &Function, caves: &mut usize, noodles: &mut usize) -> Function {
    match &**function {
        DensityFunction::RangeChoice { input, inside, .. } if matches!(&**inside, DensityFunction::Binary(BinaryOp::Min, left, _) if left == input) => {
            *caves += 1;
            input.clone()
        }
        DensityFunction::Binary(BinaryOp::Min, left, right) if matches!(&**right, DensityFunction::Reference { name, .. } if name.ends_with("caves/noodle")) => {
            *noodles += 1;
            remove_caves(left, caves, noodles)
        }
        f => f.map_children(&mut |c| remove_caves(c, caves, noodles)).map_or_else(|| function.clone(), Arc::new),
    }
}
