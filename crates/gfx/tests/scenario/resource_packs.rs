//! 场景测试：资源包（openspec 变更 texture-packs-out，specs/resource-packs/spec.md）里着色器的两条。
//!
//! CI 上没有显卡，这里守的是着色器源码里的写法；真画出来的样子由截图视图检查。

const TERRAIN: &str = include_str!("../../shaders/terrain.wgsl");
const ENTITY: &str = include_str!("../../shaders/entity.wgsl");

/// 一个函数的正文，去掉注释。
fn body(src: &str, name: &str) -> String {
    let at = src.find(&format!("fn {name}(")).unwrap_or_else(|| panic!("没有 {name}"));
    let end = src[at..].find("\n}").expect("函数有结尾") + at;
    src[at..end].lines().map(|l| l.split("//").next().unwrap()).collect::<Vec<_>>().join("\n")
}

/// 正文里「<谁>.a < 数」的那些数。
fn cutoffs(body: &str, who: &str) -> Vec<f32> {
    let key = format!("{who}.a < ");
    body.match_indices(&key)
        .map(|(i, _)| {
            let rest = &body[i + key.len()..];
            let n = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
            rest[..n].parse().expect("门槛是个数")
        })
        .collect()
}

/// 能力 resource-packs / 需求「半透明层的门槛」/ 场景「门槛两侧」
#[test]
fn translucent_cutoff_is_vanilla() {
    for (what, src, who) in [("地形", TERRAIN, "s.color"), ("实体", ENTITY, "c")] {
        let cuts = cutoffs(&body(src, "fs_glass"), who);
        assert_eq!(cuts.len(), 1, "{what}的半透明层只有一个门槛：{cuts:?}");
        assert!(25.0 / 255.0 < cuts[0], "{what}：透明度 25/255 要丢掉，门槛是 {}", cuts[0]);
        assert!(26.0 / 255.0 >= cuts[0], "{what}：透明度 26/255 要画出来，门槛是 {}", cuts[0]);
    }
}

/// 能力 resource-packs / 需求「底层只用官方的外观」/ 场景「透明度 252 的像素照常受光」
///
/// 不透明的实体层里，贴图的透明度只用来决定丢不丢，不参与算光照。
#[test]
fn texel_alpha_is_not_a_light_mark() {
    let b = body(ENTITY, "fs_main");
    assert!(b.contains("let c = texel(v);"), "贴图颜色还叫 c，下面数的才是它的透明度");
    assert_eq!(b.matches("c.a").count(), 1, "贴图的透明度只该用一次（丢像素）：\n{b}");
    assert_eq!(cutoffs(&b, "c"), [0.1], "用的那一次是丢像素的门槛");
    assert!(!b.contains("o.light"), "不透明层不改 shade 算好的光照：\n{b}");
}
