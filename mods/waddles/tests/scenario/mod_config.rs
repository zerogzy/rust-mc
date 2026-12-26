//! 场景测试：mod-config 的需求「Waddles 的配置」（openspec 变更 mod-config-commands，specs/mod-config/spec.md），2 个场景。
//!
//! - 一份 `Hooks` 只加载一次配置；要改值时先在空目录里生成默认文件，替换其中一行，再用新建的一份 `Hooks` 加载。
//! - 贴图走模组登记的渲染器：从事件总线取企鹅的 `RendererFactory`，造出渲染器，问它 `get_texture_location`。
//! - 文件只写在各测试自己的 [`ConfigDir`]（`rmc-test-` 临时目录，drop 时删掉）里。

use modapi::client::entity::{EntityRenderContent, EntityRenderer, EntityRendererContext, LivingEntityRenderState};
use modapi::client::model::ModelLayerLocation;
use modapi::{Env, Hooks, Identifier};
use modtest::{ConfigDir, RulesDir};

const FILE: &str = "waddles-local.toml";
const PENGUIN: &str = "waddles:adelie_penguin";

const ADELIE: &str = "waddles:textures/entity/penguin/adelie.png";
const ADELIE_CHILD: &str = "waddles:textures/entity/penguin/adelie_child.png";
const DARKOSTO: &str = "waddles:textures/entity/penguin/darkosto.png";

/// 新建一份只装 Waddles 的事件总线，从 `dir` 加载配置。
fn load(dir: &ConfigDir) -> Hooks {
    modtest::install_test_mods_with(&[&waddles::MOD]);
    let rules = RulesDir::new();
    let hooks = modapi::build(&[&waddles::MOD], &Env { rules_dir: rules.path().to_path_buf() }).expect("waddles 启动成功");
    hooks.load_configs(dir.path()).expect("加载配置成功");
    hooks
}

/// 用模组登记的建法造出企鹅的渲染器。
fn penguin_renderer(hooks: &Hooks) -> Box<dyn EntityRenderer> {
    let content = EntityRenderContent::of(hooks).expect("waddles 登记了渲染器");
    let ty = content.renderers.iter().map(|r| r.0).find(|t| t.id.as_str() == PENGUIN).expect("登记了企鹅的渲染器");
    let factory = content.renderer(ty).expect("取得到企鹅渲染器的建法");
    let lookup = |at: &ModelLayerLocation| content.layer(at).map(|f| f());
    factory(&mut EntityRendererContext::new(&lookup, ty.id)).expect("造得出企鹅的渲染器")
}

/// 这个渲染器给站着不动的企鹅选的贴图。
fn texture(renderer: &dyn EntityRenderer, is_baby: bool, name: Option<&str>) -> String {
    let state = LivingEntityRenderState {
        entity_type: Identifier::parse(PENGUIN).unwrap(),
        age_in_ticks: 0.0,
        body_rot: 0.0,
        y_rot: 0.0,
        x_rot: 0.0,
        walk_animation_pos: 0.0,
        walk_animation_speed: 0.0,
        is_baby,
        scale: 1.0,
        age_scale: 1.0,
        death_time: 0.0,
        has_red_overlay: false,
        is_in_water: false,
        custom_name: name.map(str::to_string),
        data: Default::default(),
    };
    renderer.get_texture_location(&state).as_str().to_string()
}

// mod-config / Waddles 的配置 / 默认文件
#[test]
fn default_file() {
    let dir = ConfigDir::new();
    load(&dir);
    assert_eq!(dir.files(), [FILE], "只装 Waddles 时配置目录里只有它的文件");
    // 注释原文：jar 里 ConfigurationHandler$General 的字符串常量
    assert_eq!(
        dir.lines(FILE),
        [
            "[general]",
            "\t#Enable that penguins drop fish (0 - 2 Raw Cod)",
            "\tdropFish = false",
            "\t#Penguins should drop experience?",
            "\tdropExp = true",
            "\t#Use the Darkosto skin variant by default?",
            "\tdarkostoDefault = false",
        ]
    );
}

// mod-config / Waddles 的配置 / 打开 darkostoDefault
#[test]
fn darkosto_default_on() {
    let dir = ConfigDir::new();

    // 对照：默认配置（darkostoDefault 是 false）
    let off = penguin_renderer(&load(&dir));
    assert_eq!(texture(&*off, false, None), ADELIE, "默认配置，没有名字的成年企鹅");
    assert_eq!(texture(&*off, true, None), ADELIE_CHILD, "默认配置，没有名字的幼年企鹅");
    assert_eq!(texture(&*off, false, Some("waddles")), ADELIE, "默认配置，名字是 waddles 的成年企鹅");

    let text = dir.read(FILE);
    assert_eq!(text.matches("darkostoDefault = false").count(), 1, "默认文件里应正好有一处 darkostoDefault = false：{text}");
    let edited = text.replace("darkostoDefault = false", "darkostoDefault = true");
    dir.write(FILE, &edited);

    let on = penguin_renderer(&load(&dir));
    assert_eq!(dir.read(FILE), edited, "改过的文件是正确的，加载时不应改写");
    assert_eq!(texture(&*on, false, None), DARKOSTO, "打开后，没有名字的成年企鹅");
    assert_eq!(texture(&*on, true, None), DARKOSTO, "打开后，没有名字的幼年企鹅");
    assert_eq!(texture(&*on, false, Some("waddles")), ADELIE, "打开后，名字是 waddles 的成年企鹅");
}
