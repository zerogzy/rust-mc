use crate::*;
use std::sync::Arc;

const GEO: &str = r#"{"minecraft:geometry":[{"description":{"texture_width":64,"texture_height":64},"bones":[
 {"name":"arm","parent":"root","pivot":[2,4,0],"cubes":[{"origin":[1,4,-1],"size":[2,6,2],"uv":[0,0]}]},
 {"name":"root","pivot":[0,0,0],"rotation":[0,90,0]}]}]}"#;
const ANIM: &str = r#"{"animations":{
 "a":{"loop":"hold_on_last_frame","animation_length":1,"bones":{"arm":{"rotation":{"0.0":[0,0,0],"1.0":{"vector":[90,0,0],"easing":"easeInQuad"}}}},"sound_effects":{"0.5":{"effect":"click"}}},
 "b":{"loop":true,"animation_length":1,"bones":{"root":{"position":{"vector":["math.sin(query.anim_time*90)",2,0]}}}}}}"#;

fn rig() -> Rigged {
    let m = Arc::new(Model::parse(GEO.as_bytes()).unwrap());
    let s = Arc::new(AnimSet::parse(ANIM.as_bytes(), &m).unwrap());
    Rigged::new(m, s, vec![Controller::new("x", 0.0)])
}

#[test]
fn model_parents_first() {
    let r = rig();
    assert_eq!(r.model.bones[0].name, "root");
    assert_eq!(r.model.bones[1].parent, Some(0));
    assert_eq!(r.model.vertices.len(), 24);
    let x = r.model.vertices.iter().map(|v| v.pos.x).fold(f32::MAX, f32::min);
    assert!((x + 3.0 / 16.0).abs() < 1e-6);
}

#[test]
fn plays_holds_and_returns() {
    let mut r = rig();
    let mut ev = Vec::new();
    let a = [Stage::new("a", Loop::Default)];
    let mut play = |r: &mut Rigged, t: f64, on: bool| {
        let mut ev2 = Vec::new();
        r.tick(t, |_, c, s| if on { c.set(s, &a); Play::Continue } else { Play::Stop }, &mut ev2);
        ev.extend(ev2);
    };
    play(&mut r, 100.0, true);
    play(&mut r, 100.5, true);
    play(&mut r, 110.5, true);
    let x = r.pose[1].rot.x.to_degrees();
    assert!((x + 22.5).abs() < 3.0, "{x}");
    play(&mut r, 140.0, true);
    play(&mut r, 141.0, true);
    assert!((r.pose[1].rot.x.to_degrees() + 90.0).abs() < 1e-3);
    play(&mut r, 142.0, false);
    play(&mut r, 144.5, false);
    let x = r.pose[1].rot.x.to_degrees();
    assert!((x + 45.0).abs() < 1.0, "{x}");
    play(&mut r, 150.0, false);
    assert_eq!(r.pose[1].rot.x, 0.0);
    assert_eq!(ev.len(), 1);
}

#[test]
fn molang_and_loop() {
    let mut r = rig();
    let b = [Stage::new("b", Loop::Default)];
    for t in [0.0, 0.1, 10.1] {
        r.tick(t, |_, c, s| { c.set(s, &b); Play::Continue }, &mut Vec::new());
    }
    assert!((r.pose[0].pos.x - 45f32.to_radians().sin()).abs() < 0.02, "{:?}", r.pose[0]);
    assert_eq!(r.pose[0].pos.y, 2.0);
}

#[test]
fn eases_match_shape() {
    for n in ["easeInSine", "easeOutExpo", "easeInOutBack", "easeOutBounce", "easeInCirc"] {
        let e = Ease::named(n);
        assert!(e.at(0.0, None).abs() < 1e-2 && (e.at(1.0, None) - 1.0).abs() < 1e-2, "{n}");
    }
    assert_eq!(Ease::named("step").at(0.7, None), 0.5);
}

/// 有资源库时把整个枪械模组的模型和动作都读一遍。
#[test]
fn reads_every_gun() {
    let root = std::path::Path::new(r"C:\Users\12953\Documents\CraftSim\资源库\pointblank\资源\assets\pointblank");
    let Ok(dir) = std::fs::read_dir(root.join("geo/item")) else { return };
    let mut n = 0;
    for f in dir.flatten() {
        let m = Model::parse(&std::fs::read(f.path()).unwrap()).unwrap();
        assert!(!m.bones.is_empty());
        let name = f.file_name().to_string_lossy().replace(".geo.json", ".animation.json");
        if let Ok(a) = std::fs::read(root.join("animations/item").join(name)) {
            let m = Arc::new(m);
            let s = Arc::new(AnimSet::parse(&a, &m).unwrap());
            for k in s.names() {
                let mut r = Rigged::new(m.clone(), s.clone(), vec![Controller::new("x", 0.0)]);
                let st = [Stage::new(k, Loop::Hold)];
                for t in 0..30 {
                    r.tick(t as f64 * 3.3, |_, c, s| { c.set(s, &st); Play::Continue }, &mut Vec::new());
                    assert!(r.pose.iter().all(|p| p.rot.is_finite() && p.pos.is_finite() && p.scale.is_finite()), "{k}");
                }
                n += 1;
            }
        }
    }
    println!("{n} 段动作");
}
