// 移植 Horizon 833aa39ae crates/horizon-client-render/src/entity.wgsl 的 armor_glint_uv、glint_over
// 和 hud.wgsl 的图标遮罩。这里用界面图集，自己做循环双线性采样，在原来的片元内叠色。
fn glint_uv(model: vec2<f32>, ticks: f32) -> vec2<f32> {
    let angle = 0.17453292;
    let c = cos(angle);
    let s = sin(angle);
    return vec2(model.x * c - model.y * s - (ticks % 110000.0) / 110000.0,
                model.x * s + model.y * c + (ticks % 30000.0) / 30000.0);
}

// Gui::new 在白点后依次放物品和盔甲两张 128×128 的图，各留一列间隔。
fn glint_rgb(sheet: texture_2d<f32>, uv: vec2<f32>, armor: bool) -> vec3<f32> {
    let origin = vec2<i32>(select(2, 131, armor), 0);
    let p = fract(uv) * 128.0 - 0.5;
    let a = vec2<i32>(floor(p)) & vec2<i32>(127);
    let b = (a + vec2<i32>(1)) & vec2<i32>(127);
    let f = fract(p);
    let top = mix(textureLoad(sheet, origin + a, 0), textureLoad(sheet, origin + vec2(b.x, a.y), 0), f.x);
    let low = mix(textureLoad(sheet, origin + vec2(a.x, b.y), 0), textureLoad(sheet, origin + b, 0), f.x);
    let g = 0.75 * mix(top, low, f.y).rgb;
    return g * g;
}
