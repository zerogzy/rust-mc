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
