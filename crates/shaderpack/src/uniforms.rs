//! 标准 uniform 的名字表。
//! 照 Iris 82c5f0ad net/irisshaders/iris/uniforms/**（各个 `add*Uniforms`）。

use std::sync::LazyLock;

/// 多久变一次，决定放在哪个块里（design.md D4）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frequency {
    Frame,
    /// 变换块或 push constant
    Draw,
}

pub struct StandardUniform {
    pub name: &'static str,
    /// GLSL 类型
    pub ty: &'static str,
    pub frequency: Frequency,
    pub meaning: &'static str,
    /// 引擎现在给不出的原因；`None` 是给得出
    pub missing: Option<&'static str>,
}

/// 每行：名字 类型 意思 [| 给不出的原因]。`*` 开头的是每次绘制变的。
const TABLE: &str = "
ambientLight float 维度的环境光
anisotropicFiltering int 各向异性过滤的档位
aspectRatio float 画面宽比高
bedrockLevel int 世界最低高度
biome int 相机所在群系的编号，和 BIOME_* 一致
biome_category int 群系分类，和 CAT_* 一致 | 引擎的群系表没有这个分类，要照 BiomeUniforms.java 按群系名推
biome_precipitation int 群系的降水：0 没有、1 雨、2 雪
BiomeTemp float 群系温度的平滑值
blindFactor float 失明程度的平方（1 减 blindness 再平方反过来）
blindness float 失明效果 0～1 | 药水效果表里有失明，但没有强度随时间的变化
*blockEntityId int 正在画的方块实体的编号（block.properties）
bossBattle int OptiFine 的首领战类型，Iris 没有登记，包里读到 0 | Iris 也不给，照它给 0
burningSmooth float 着火的平滑值
cameraPosition vec3 相机的世界坐标，离原点远时会整段平移（CameraUniforms.java）
cameraPositionFract vec3 相机坐标的小数部分
cameraPositionInt ivec3 相机坐标的整数部分
centerDepthSmooth float 画面中心的深度，按 centerDepthHalflife 平滑；着色器里换成读 1×1 的贴图 iris_centerDepthSmooth
chunkFadeTimeInv float 区块淡入时间的倒数 | 引擎的区块不淡入，给 0
cloudHeight float 云的高度
cloudTime float 云的移动
constantMood float 洞穴氛围的不清零版 | 引擎没有洞穴氛围值
currentColorSpace int 色彩空间，0 是 sRGB
currentDate ivec3 本机的年月日
currentPlayerAir float 剩余的气，0～1 | 引擎没有憋气
currentPlayerArmor float 护甲值，0～1
currentPlayerHealth float 生命，0～1
currentPlayerHunger float 饥饿，0～1
*currentRenderedItemId int 正在画的物品的编号（item.properties）
currentSelectedBlockId int 指着的方块的编号
currentSelectedBlockPos vec3 指着的方块中心相对相机的位置
currentTime ivec3 本机的时分秒
currentYearTime ivec2 今年过了几秒、还剩几秒
darknessFactor float 黑暗效果的强度 | 引擎没有黑暗效果
darknessLightFactor float 黑暗效果让光照变暗的量 | 引擎没有黑暗效果
dawnDusk float 日出日落的程度
day float 白天的程度
dhFarPlane float 远景的远裁剪面
dhNearPlane float 远景的近裁剪面
dhPreviousProjection mat4 上一帧的远景投影
dhProjection mat4 远景投影，OpenGL 的深度范围
dhProjectionInverse mat4 远景投影的逆
dhRenderDistance int 远景视距，格
effectStrength float 高速移动的效果强度
endFlashIntensity float 末地闪光的强度 | 引擎没有末地闪光
endFlashPosition vec3 末地闪光在视图空间的方向 | 引擎没有末地闪光
*entityColor vec4 实体的覆盖色（受伤、闪烁）
*entityId int 正在画的实体的编号（entity.properties）
eyeAltitude float 相机的高度
eyeBrightness ivec2 眼睛处的方块光、天光，0～240
eyeBrightnessM float 眼睛处天光的平滑值，0～1
eyeBrightnessSmooth ivec2 eyeBrightness 按 eyeBrightnessHalflife 平滑
eyePosition vec3 玩家眼睛的世界坐标
far float 视距，格
feetInWater bool 脚在水里
firstPersonCamera bool 是不是第一人称
fogColor vec3 雾的颜色
fogDensity float 雾的浓度，小于 0 当 0
fogEnd float 雾的终点
fogMode int 2048 指数雾、9729 线性雾
fogShape int 雾的形状，Vulkan 版固定是 1
fogStart float 雾的起点
frameCounter int 帧数，到 720720 归零
frameTime float 上一帧用的秒数
frameTimeCounter float 累计的秒数，到 3600 归零
frameTimeSmooth float frameTime 的平滑值
gbufferModelView mat4 视图矩阵
gbufferModelViewInverse mat4 视图矩阵的逆
gbufferPreviousModelView mat4 上一帧的视图矩阵
gbufferPreviousProjection mat4 上一帧的投影
gbufferProjection mat4 投影，OpenGL 的深度范围（-1～1）
gbufferProjectionInverse mat4 投影的逆
glintAlpha float 附魔光效的强度 | 引擎没有这个设置，给 0.75
hasCeiling bool 维度有没有顶
hasSkylight bool 维度有没有天光
heavyFog bool 有没有浓雾（下界、Boss 战）
heightLimit int 世界的总高度
heldBlockLightColor vec3 主手方块的光色 | 引擎的方块光没有颜色，给白色
heldBlockLightColor2 vec3 副手方块的光色 | 引擎的方块光没有颜色，给白色
heldBlockLightValue int 主手方块的亮度
heldBlockLightValue2 int 副手方块的亮度
heldItemId int 主手物品的编号
heldItemId2 int 副手物品的编号
hideGUI bool 界面藏没藏（F1）
inSwimmingAnimation bool 是不是游泳姿势
isDry float 群系没有降水的平滑值
isElytraFlying bool 在用鞘翅飞
isEyeInCave float 眼睛处没有天光的程度
isEyeInWater int 0 空气、1 水、2 岩浆、3 细雪
isPrecipitationRain float 正在下雨的平滑值
isRainy float 群系下雨的平滑值
isRiding bool 在骑乘
isRightHanded bool 惯用右手 | 引擎没有左右手设置，给真
isSnowy float 群系下雪的平滑值
isSpectator bool 旁观模式
is_burning bool 着火
is_hurt bool 正在受伤
is_invisible bool 隐身 | 引擎没有隐身
is_on_ground bool 站在地上
is_sneaking bool 潜行
is_sprinting bool 疾跑
lightningBoltPosition vec4 闪电相对相机的位置，w 是有没有 | 引擎的雷暴只有声音，没有闪电实体
logicalHeightLimit int 维度的逻辑高度
maxPlayerAir float 气的上限 | 引擎没有憋气，给 300
maxPlayerArmor float 护甲上限，固定 50
maxPlayerHealth float 生命上限
maxPlayerHunger float 饥饿上限，固定 20
moonBrightness float 夜晚的亮度
moonPhase int 月相 0～7
moonPosition vec3 月亮在视图空间的位置，长度 100
near float 近裁剪面，固定 0.05
night float 夜晚的程度
nightVision float 夜视的强度
pi float 圆周率
playerBodyVector vec3 玩家身体的朝向
playerLookVector vec3 玩家看的方向
playerMood float 洞穴氛围 0～1 | 引擎没有洞穴氛围值
previousCameraPosition vec3 上一帧的相机坐标，和 cameraPosition 同样平移
previousCameraPositionFract vec3 上一帧相机坐标的小数部分
previousCameraPositionInt ivec3 上一帧相机坐标的整数部分
previousEndFlashIntensity float 上一刻末地闪光的强度 | 引擎没有末地闪光
rainFactor float 雨强的平滑值
rainStrength float 雨强 0～1
rainStrengthS float 雨强的平滑值
rainStrengthS2 float 雨强的平滑值
rainStrengthShiningStars float 雨强的平滑值，给星星用
rainfall float 群系的降水量
relativeEyePosition vec3 相机减眼睛的位置
relativeVehiclePosition vec3 相机减坐骑的位置
*renderStage int 正在画什么，MC_RENDER_STAGE_*
screenBrightness float 亮度设置 0～1
seaLevel int 海平面
shadowAngle float 投影子的天体的角度 0～0.5
shadowFade float 日夜交替时影子淡出的程度
shadowLightPosition vec3 太阳和月亮里在地平线上的那个，视图空间
shadowModelView mat4 阴影的视图矩阵
shadowModelViewInverse mat4 阴影视图矩阵的逆
shadowProjection mat4 阴影的投影，OpenGL 的深度范围
shadowProjectionInverse mat4 阴影投影的逆
shdFade float 日夜交替时影子淡出的程度（另一个公式）
skyColor vec3 天空的颜色
sneakSmooth float 潜行的平滑值
starter float 刚进世界时从 0 到 1
sunAngle float 太阳的角度 0～1
sunPosition vec3 太阳在视图空间的位置，长度 100
temperature float 群系的温度
textureFilteringMode int 贴图过滤方式 0 无、1 RGSS、2 各向异性
textureReloadCount int 贴图重新加载的次数
thunderStrength float 雷暴强度 0～1
timeAngle float 一天里的时刻 0～1
timeBrightness float 正午附近的亮度
touchmybody float 受伤的平滑值
upPosition vec3 视图空间的上方，长度 100
vehicleId int 坐骑的编号
vehicleInWater bool 坐骑在水里
vehicleLookVector vec3 坐骑的朝向
velocity float 相机的速度
viewHeight float 画面高
viewWidth float 画面宽
wetness float 雨强按 wetnessHalflife、drynessHalflife 平滑
worldDay int 第几天
worldTime int 一天里的刻，0～23999
physics_foamAmount float Physics Mod 的海浪 | Physics Mod 装上时由它自己设，只在它定义的 PHYSICS_OCEAN 宏里才声明
physics_foamOpacity float Physics Mod 的海浪 | Physics Mod 装上时由它自己设，只在它定义的 PHYSICS_OCEAN 宏里才声明
physics_gameTime float Physics Mod 的海浪 | Physics Mod 装上时由它自己设，只在它定义的 PHYSICS_OCEAN 宏里才声明
physics_globalTime float Physics Mod 的海浪 | Physics Mod 装上时由它自己设，只在它定义的 PHYSICS_OCEAN 宏里才声明
physics_iterationsNormal int Physics Mod 的海浪 | Physics Mod 装上时由它自己设，只在它定义的 PHYSICS_OCEAN 宏里才声明
physics_modelOffset vec3 Physics Mod 的海浪 | Physics Mod 装上时由它自己设，只在它定义的 PHYSICS_OCEAN 宏里才声明
physics_oceanHeight float Physics Mod 的海浪 | Physics Mod 装上时由它自己设，只在它定义的 PHYSICS_OCEAN 宏里才声明
physics_oceanWaveHorizontalScale float Physics Mod 的海浪 | Physics Mod 装上时由它自己设，只在它定义的 PHYSICS_OCEAN 宏里才声明
physics_rippleRange float Physics Mod 的海浪 | Physics Mod 装上时由它自己设，只在它定义的 PHYSICS_OCEAN 宏里才声明
physics_textureOffset ivec2 Physics Mod 的海浪 | Physics Mod 装上时由它自己设，只在它定义的 PHYSICS_OCEAN 宏里才声明
physics_waveOffset vec2 Physics Mod 的海浪 | Physics Mod 装上时由它自己设，只在它定义的 PHYSICS_OCEAN 宏里才声明
*atlasSize ivec2 正在用的贴图集的尺寸，不是贴图集时是 0
*blendFunc ivec4 混合的四个因子 | 着色器里读到 0：引擎每次绘制的数据里没有它，试点包没有用到
*gtextureId int 正在用的贴图的编号 | 着色器里读到 0：引擎的贴图没有 OpenGL 的编号
gtextureSize ivec2 正在用的贴图的尺寸，着色器里直接问贴图
u_ModelViewProjectionMatrix mat4 投影乘视图，着色器里自己乘
*iris_currentAlphaTest float alpha 测试的参考值
*alphaTestRef float alpha 测试的参考值
";

/// 全部标准 uniform，按名字排。
pub fn table() -> &'static [StandardUniform] {
    static T: LazyLock<Vec<StandardUniform>> = LazyLock::new(|| {
        let mut v: Vec<StandardUniform> = TABLE
            .lines()
            .filter(|l| !l.is_empty())
            .map(|l| {
                let (l, missing) = l.split_once(" | ").map_or((l, None), |(a, b)| (a, Some(b)));
                let mut p = l.splitn(3, ' ');
                let mut next = || p.next().unwrap_or("");
                let (name, ty, meaning) = (next(), next(), next());
                let frequency = if name.starts_with('*') { Frequency::Draw } else { Frequency::Frame };
                StandardUniform { name: name.trim_start_matches('*'), ty, frequency, meaning, missing }
            })
            .collect();
        v.sort_by_key(|u| u.name);
        v
    });
    &T
}

/// HardcodedCustomUniforms.java 的一组：BSL、Complementary 等包自己会定义的。Iris 82c5f0ad 里这个类没有地方调用，
/// 所以包写了就用包的；没写的仍然给值。
const FALLBACK: &str = "timeAngle timeBrightness moonBrightness shadowFade rainStrengthS rainStrengthShiningStars rainStrengthS2 blindFactor \
isDry isRainy isSnowy isEyeInCave velocity starter frameTimeSmooth eyeBrightnessM rainFactor BiomeTemp day night dawnDusk shdFade \
isPrecipitationRain touchmybody sneakSmooth burningSmooth effectStrength";

/// 包可以自己定义来顶替的。
pub fn replaceable(name: &str) -> bool {
    FALLBACK.split_whitespace().any(|n| n == name)
}

pub fn find(name: &str) -> Option<&'static StandardUniform> {
    let t = table();
    t.binary_search_by_key(&name, |u| u.name).ok().map(|i| &t[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_is_complete() {
        for u in table() {
            assert!(!u.meaning.is_empty() && crate::ValueType::from_glsl(u.ty).is_some(), "{}", u.name);
        }
        assert!(table().windows(2).all(|w| w[0].name < w[1].name), "名字重复");
        assert_eq!(find("eyeBrightness").unwrap().ty, "ivec2");
        assert_eq!(find("entityId").unwrap().frequency, Frequency::Draw);
        assert!(find("playerMood").unwrap().missing.is_some() && find("nope").is_none());
    }
}
