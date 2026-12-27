//! 能力 shaderpack-distant 里不用显卡的场景测试（openspec/changes/shaderpack-distant/specs/shaderpack-distant/spec.md）。
//! 对照值来自 Iris 82c5f0ad 的 DHCompatInternal、StandardMacros、CompositeRenderer、ComputeProgram。

use shaderpack::plan::{FramePlan, Geometry, plan};
use shaderpack::values::{FrameValues, Scene};
use shaderpack::{Env, Outcome, Pack, Source, Translated, Value, translate};
use std::collections::BTreeMap;

const VSH: &str = "#version 330 compatibility
varying vec4 tint;
void main() { gl_Position = ftransform(); tint = gl_Color; }
";
const FSH: &str = "#version 330 compatibility
varying vec4 tint;
void main() { gl_FragData[0] = tint; }
";

fn load(files: &[(&str, &str)], env: &Env) -> Pack {
    let source = Source::from_files("t", files.iter().map(|(n, s)| (*n, s.as_bytes().to_vec())));
    Pack::load(&source, &BTreeMap::new(), env).unwrap_or_else(|e| panic!("{}", e.0))
}

fn planned(files: &[(&str, &str)], env: &Env) -> (FramePlan, Translated) {
    let pack = load(files, env);
    let t = translate(&pack);
    let set = pack.dimension("minecraft:overworld").expect("主世界");
    (plan(&pack, set, &t, [1601, 900]).unwrap_or_else(|e| panic!("{}", e.0)), t)
}

/// 近处的地形、阴影、`final` 都有的包，再加给的几个文件。
fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut v = Vec::new();
    for (a, b) in [("gbuffers_terrain.vsh", "gbuffers_terrain.fsh"), ("shadow.vsh", "shadow.fsh"), ("final.vsh", "final.fsh")] {
        v.extend([(a, VSH), (b, FSH)]);
    }
    v.extend(more);
    v
}

const DH: [(&str, &str); 4] = [("dh_terrain.vsh", VSH), ("dh_terrain.fsh", FSH), ("dh_shadow.vsh", VSH), ("dh_shadow.fsh", FSH)];

#[test]
fn a_pack_without_distant_programs_draws_no_distant_terrain() {
    let (p, _) = planned(&with(&[]), &Env::default());
    for g in [Geometry::DhTerrain, Geometry::DhWater, Geometry::DhShadow] {
        assert!(!p.geometry.contains_key(&g), "{g:?}");
    }
    // 只有 dh_water 也不画
    let (p, _) = planned(&with(&[("dh_water.vsh", VSH), ("dh_water.fsh", FSH)]), &Env::default());
    assert!(!p.geometry.contains_key(&Geometry::DhWater));
}

#[test]
fn distant_water_uses_its_own_program_or_falls_back_to_terrain() {
    let (p, _) = planned(&with(&DH), &Env::default());
    assert_eq!(p.geometry[&Geometry::DhWater], "dh_terrain");
    let own = [DH.as_slice(), &[("dh_water.vsh", VSH), ("dh_water.fsh", FSH)]].concat();
    let (p, _) = planned(&with(&own), &Env::default());
    assert_eq!(p.geometry[&Geometry::DhWater], "dh_water");
    assert!(p.late.contains(&Geometry::DhWater) && !p.late.contains(&Geometry::DhTerrain));
}

#[test]
fn distant_shadows_follow_the_switch() {
    for (text, on) in [("dhShadow.enabled=true", true), ("dhShadow.enabled=false", false), ("", false)] {
        let files = [DH.as_slice(), &[("shaders.properties", text)]].concat();
        let (p, _) = planned(&with(&files), &Env::default());
        assert_eq!(p.geometry.contains_key(&Geometry::DhShadow), on, "{text:?}");
        assert!(p.geometry.contains_key(&Geometry::DhTerrain));
    }
}

#[test]
fn turning_distant_terrain_off_hides_the_macro() {
    let fsh = "#version 330 compatibility
varying vec4 tint;
#ifdef DISTANT_HORIZONS
uniform float dhFarPlane;
#else
uniform float dhNearPlane;
#define dhFarPlane dhNearPlane
#endif
void main() { gl_FragData[0] = tint * dhFarPlane; }
";
    for (on, name) in [(true, "dhFarPlane"), (false, "dhNearPlane")] {
        let files = [DH.as_slice(), &[("composite.vsh", VSH), ("composite.fsh", fsh)]].concat();
        let (p, t) = planned(&with(&files), &Env { distant_horizons: on, ..Env::default() });
        let Outcome::Ok(c) = &t.programs["composite"] else { panic!("{:?}", t.programs["composite"]) };
        assert_eq!(c.manifest.frame_uniforms, [name]);
        assert_eq!(p.geometry.contains_key(&Geometry::DhTerrain), on);
    }
}

#[test]
fn the_far_plane_follows_the_render_distance() {
    let pack = load(&with(&[]), &Env::default());
    let mut v = FrameValues::new(&pack.dimension("minecraft:overworld").unwrap().directives, pack.custom_uniforms());
    let mut scene = Scene { far: 256.0, dh_far: 4000.0, screen: [1600, 900], ..Scene::default() };
    v.step(&scene);
    let far = 4512.0 * std::f32::consts::SQRT_2;
    assert_eq!(v.get("dhRenderDistance"), Some(Value::Int(4000)));
    assert_eq!(v.get("dhFarPlane"), Some(Value::Float(far)));
    let depth = |d: f32| {
        let p = v.matrices().dh_projection * glam::Vec4::new(0.0, 0.0, -d, 1.0);
        p.z / p.w * 0.5 + 0.5
    };
    assert!((depth(far) - 1.0).abs() < 1e-4, "{}", depth(far));
    assert!(depth(256.0 * 0.4).abs() < 1e-4);
    // 近处有空缺、远景顶到跟前时，脚下也不能被切掉
    scene.dh_close = true;
    v.step(&scene);
    assert_eq!(v.get("dhNearPlane"), Some(Value::Float(1.0)));
}

/// 远景的程序：顶点自己取数，片元先按圈裁，两边在同一个位置上接。
#[test]
fn distant_programs_pull_vertices_and_clip_rings() {
    let vsh = "#version 330 compatibility
uniform mat4 dhProjection;
flat out int material;
varying vec4 tint;
varying vec2 light;
void main() {
    gl_Position = dhProjection * gl_ModelViewMatrix * gl_Vertex;
    tint = gl_Color;
    light = (gl_TextureMatrix[1] * gl_MultiTexCoord1).xy;
    material = dhMaterialId == DH_BLOCK_WATER ? 1 : 0;
}
";
    let fsh = "#version 330 compatibility
flat in int material;
varying vec4 tint;
varying vec2 light;
void main() { gl_FragData[0] = dh_hasTexture() ? dh_sampleTexture() : tint * light.x * float(material); }
";
    let (_, t) = planned(&with(&[("dh_terrain.vsh", vsh), ("dh_terrain.fsh", fsh)]), &Env::default());
    let Outcome::Ok(p) = &t.programs["dh_terrain"] else { panic!("{:?}", t.programs["dh_terrain"]) };
    assert!(matches!(&p.terrain, Some(Ok(_))), "{:?}", p.terrain.as_ref().map(|t| t.as_ref().err()));
    assert!(p.fragment_glsl.contains("if (!rmc_mine(rmc_ring)) { discard; }"));
    // 近处的地形不裁
    let Outcome::Ok(near) = &t.programs["gbuffers_terrain"] else { panic!() };
    assert!(!near.fragment_glsl.contains("rmc_mine"));
}

/// BSL 自己定义 `shadowFade`、`timeAngle`：用包的，不用引擎顶替的那份；真正自带的不许改。
#[test]
fn a_pack_may_define_the_fallback_uniforms_itself() {
    let props = "uniform.float.timeAngle=0.75\nuniform.float.shadowFade=timeAngle * 2.0\nuniform.float.frameTime=9.0\n";
    let pack = load(&with(&[("shaders.properties", props)]), &Env::default());
    let mut v = FrameValues::new(&pack.dimension("minecraft:overworld").unwrap().directives, pack.custom_uniforms());
    v.step(&Scene { dt: 0.5, screen: [1600, 900], ..Scene::default() });
    assert_eq!(v.get("timeAngle"), Some(Value::Float(0.75)));
    assert_eq!(v.get("shadowFade"), Some(Value::Float(1.5)));
    assert_eq!(v.get("frameTime"), Some(Value::Float(0.5)));
    assert!(pack.warnings.iter().any(|w| w.contains("frameTime")) && !pack.warnings.iter().any(|w| w.contains("timeAngle")), "{:?}", pack.warnings);
}

// ───────────────────────── 计算着色器 ─────────────────────────

/// 往 `image` 里写一个颜色；`more` 是另外的声明。
fn csh(image: &str, more: &str) -> String {
    format!(
        "#version 430 compatibility
layout(local_size_x = 8, local_size_y = 8) in;
{more}
layout(rgba8) uniform image2D {image};
void main() {{ imageStore({image}, ivec2(gl_GlobalInvocationID.xy), vec4(1.0)); }}
"
    )
}

/// 先后和组数
#[test]
fn computes_run_before_their_fullscreen_program() {
    let half = csh("colorimg3", "const vec2 workGroupsRender = vec2(0.5, 0.5);");
    let files = [
        ("deferred2_a.csh", half.as_str()),
        ("deferred2.csh", &half),
        ("deferred2.vsh", VSH),
        ("deferred2.fsh", FSH),
    ];
    let (p, t) = planned(&with(&files), &Env::default());
    assert_eq!(p.deferred.len(), 1);
    assert!(p.deferred[0].draw);
    assert_eq!(p.deferred[0].computes, ["deferred2", "deferred2_a"]);
    for c in &p.deferred[0].computes {
        assert_eq!(t.computes[c].as_ref().unwrap().dispatch([1601, 900]), [101, 57, 1]);
    }
    // 没写的按整个画面，写死的照写的
    let (whole, fixed) = (csh("colorimg3", ""), csh("colorimg3", "const ivec3 workGroups = ivec3(3, 2, 1);"));
    let (_, t) = planned(&with(&[("deferred.csh", &whole), ("deferred1.csh", &fixed)]), &Env::default());
    assert_eq!(t.computes["deferred"].as_ref().unwrap().dispatch([1601, 900]), [201, 113, 1]);
    assert_eq!(t.computes["deferred1"].as_ref().unwrap().dispatch([1601, 900]), [3, 2, 1]);
}

/// 只有计算的自成一遍，读写正在读的那一张，不翻目标。
#[test]
fn a_compute_only_pass_flips_nothing() {
    let write = "#version 330 compatibility
/* RENDERTARGETS:3 */
void main() { gl_FragData[0] = vec4(1.0); }
";
    let c = csh("colorimg3", "");
    let files = [("deferred.vsh", VSH), ("deferred.fsh", write), ("deferred1.csh", &c), ("deferred2.vsh", VSH), ("deferred2.fsh", write)];
    let (p, _) = planned(&with(&files), &Env::default());
    let got: Vec<_> = p.deferred.iter().map(|x| (x.program.as_str(), x.draw, x.writes.len(), x.reads.contains(&3))).collect();
    assert_eq!(got, [("deferred", true, 1, false), ("deferred1", false, 0, true), ("deferred2", true, 1, true)]);
    // 只有图像用到的目标也要建
    let c = csh("colorimg9", "");
    let (p, _) = planned(&with(&[("prepare.csh", &c)]), &Env::default());
    assert!(p.targets.contains_key(&9));
}

/// `setup` 只跑一次，`shadow` 每帧在画阴影之前；关了阴影就没有。
#[test]
fn setup_and_shadow_computes_have_their_own_place() {
    let (a, b) = (csh("colorimg5", "const ivec3 workGroups = ivec3(1, 1, 1);"), csh("shadowcolorimg1", ""));
    let files = [("setup.csh", a.as_str()), ("shadow.csh", &b)];
    let (p, _) = planned(&with(&files), &Env::default());
    assert_eq!(p.setup[0].computes, ["setup"]);
    assert_eq!(p.shadow_first[0].computes, ["shadow"]);
    assert!(p.shadow_targets.contains_key(&1) && p.targets.contains_key(&5));
    let off = [files.as_slice(), &[("shaders.properties", "shadow.enabled=false")]].concat();
    let (p, _) = planned(&with(&off), &Env::default());
    assert!(p.shadow_first.is_empty());
}

/// shaderpack-distant / 计算着色器照 Iris / 有一个编不过
#[test]
fn a_broken_compute_rejects_the_pack() {
    let good = csh("colorimg3", "");
    for (bad, why) in [(csh("voxels", ""), "voxels"), (good.replace("void main() {", "void main() { int a = ;"), "composite.csh:")] {
        let files = [("composite.csh", bad.as_str()), ("composite_a.csh", &good), ("composite.vsh", VSH), ("composite.fsh", FSH)];
        let pack = load(&with(&files), &Env::default());
        let t = translate(&pack);
        assert!(t.computes["composite_a"].is_ok() && matches!(t.programs["composite"], Outcome::Ok(_)), "只有 composite.csh 是坏的");
        let e = plan(&pack, pack.dimension("minecraft:overworld").unwrap(), &t, [1600, 900]).err().expect("有编不过的计算着色器还能用");
        assert!(e.0.contains("composite") && e.0.contains(why), "要写明是哪一个、为什么：{}", e.0);
    }
}

/// 图像的格式照目标实际的，不照包写的；整数和小数对不上的报错。
#[test]
fn image_formats_follow_the_target() {
    let fsh = "#version 330 compatibility
/*
const int colortex3Format = RGBA16F;
const int colortex4Format = R32UI;
*/
void main() { gl_FragData[0] = vec4(1.0); }
";
    let (a, b) = (csh("colorimg3", ""), csh("colorimg4", ""));
    // 有编不过的计算着色器就排不出规划，只看翻译
    let t = translate(&load(&with(&[("composite.vsh", VSH), ("composite.fsh", fsh), ("composite.csh", &a), ("composite_a.csh", &b)]), &Env::default()));
    let c = t.computes["composite"].as_ref().unwrap();
    assert!(c.glsl.contains("rgba16f") && !c.glsl.contains("rgba8"), "{}", c.glsl);
    assert!(t.computes["composite_a"].as_ref().is_err_and(|e| e.contains("colorimg4")), "{:?}", t.computes["composite_a"]);
}

/// 各种写法：共享的二维数组、屏障、图像当参数、内置量。
#[test]
fn compute_features_translate() {
    let text = "#version 430 compatibility
layout(local_size_x = 4, local_size_y = 4) in;
shared vec4 cells[4][4];
shared float total;
layout(rgba8) uniform image2D colorimg3;
uniform sampler2D depthtex0;
uniform sampler2D colortex1;
uniform float viewWidth;
vec4 pick(readonly image2D from, ivec2 at) { return imageLoad(from, clamp(at, ivec2(0), imageSize(from) - 1)); }
void main() {
    uvec2 me = gl_LocalInvocationID.xy;
    cells[me.y][me.x] = pick(colorimg3, ivec2(gl_WorkGroupID.xy * gl_WorkGroupSize.xy + me));
    memoryBarrierShared();
    barrier();
    if (gl_LocalInvocationIndex == 0u) {
        for (int i = 0; i < 16; i++) { total += cells[i / 4][i % 4].x; }
        groupMemoryBarrier();
    }
    barrier();
    vec4 c = texture(colortex1, vec2(me) / viewWidth) + texelFetch(depthtex0, ivec2(me), 0);
    imageStore(colorimg3, ivec2(gl_GlobalInvocationID.xy), c * total * float(gl_NumWorkGroups.x));
}
";
    let (p, t) = planned(&with(&[("composite.csh", text)]), &Env::default());
    let c = t.computes["composite"].as_ref().unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(p.composite[0].computes, ["composite"]);
    assert_eq!((c.local, c.samplers.len(), c.images.len()), ([4, 4, 1], 2, 1));
    // 图像接在采样器后面，不撞
    assert_eq!(c.images[0].binding, 4);
    // 两种屏障各在：OpControlBarrier（224）两个，OpMemoryBarrier（225）在函数里一个
    let (mut at, mut ops) = (5, BTreeMap::new());
    while at < c.code.len() {
        *ops.entry(c.code[at] & 0xffff).or_insert(0) += 1;
        at += (c.code[at] >> 16).max(1) as usize;
    }
    assert_eq!((ops.get(&224), ops.get(&225)), (Some(&2), Some(&1)));
}
