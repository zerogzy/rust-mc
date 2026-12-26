// 照抄原版 26.3 net/minecraft/world/level/levelgen/{NoiseGeneratorSettings,NoiseRouter}.java 的字段；without_caves 是本项目的（design.md D7）

use std::sync::Arc;

use crate::density::{BinaryOp, DensityFunction, Function, UnaryOp};
use crate::material::MaterialRule;
use crate::noise::BlendedNoise;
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

/// 比 `function` 只大不小、又不用算三维混合噪声的函数：把噪声换成它的上界。噪声外面套着不单调的运算、
/// 或者根本没有这种噪声时是 `None`。
pub(crate) fn ceiling(function: &Function) -> Option<Function> {
    use DensityFunction as F;
    fn noisy(f: &Function) -> bool {
        let mut any = matches!(&**f, F::OldBlendedNoise(_));
        if let F::Reference { function, .. } = &**f {
            any = noisy(function);
        }
        f.for_each_child(&mut |c| any |= noisy(c));
        any
    }
    fn positive(f: &Function) -> bool {
        f.constant().is_some_and(|v| v > 0.0)
    }
    fn raise(f: &Function, ok: &mut bool) -> Function {
        if !noisy(f) {
            return f.clone();
        }
        let monotonic = match &**f {
            F::Reference { function, .. } => return raise(function, ok),
            F::OldBlendedNoise(_) => return Arc::new(F::Constant(BlendedNoise::CEILING)),
            F::Cache(_) | F::BlendDensity(_) | F::Interpolated { .. } | F::Clamp { .. } => true,
            F::Unary(op, _) => matches!(op, UnaryOp::Cube | UnaryOp::HalfNegative | UnaryOp::QuarterNegative | UnaryOp::Squeeze),
            F::Binary(op, a, b) => match op {
                BinaryOp::Add | BinaryOp::Min | BinaryOp::Max => true,
                BinaryOp::Mul => positive(a) || positive(b),
                _ => false,
            },
            F::Lerp { alpha, .. } => !noisy(alpha) && alpha.range().min >= 0.0 && alpha.range().max <= 1.0,
            _ => false,
        };
        *ok &= monotonic;
        f.map_children(&mut |c| raise(c, ok)).map_or_else(|| f.clone(), Arc::new)
    }
    let mut ok = noisy(function);
    let raised = raise(function, &mut ok);
    ok.then_some(raised)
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
