//! 客户端入口。
//!
//! 用法：
//!   client                      正常运行：进标题画面（单人游戏、设置、按键绑定都在里面）
//!                               键位都能在“选项 → 按键控制 → 按键绑定”里改；默认和原版一样，只有 Ctrl = 趴下、双击 W 疾跑不同
//!   client --world 名字         跳过标题画面，直接进 saves 下的这个世界
//!   client --view 32            完整方块的视距（区块），盖过设置
//!   client --lod 6              远景级数（每级半径翻倍；0 = 不要远景），盖过设置
//!   client --jar <路径>         原版客户端 jar（不给就自动找）
//!   client --start x y z 偏航 俯仰   起始位置和朝向（度，原版 yRot/xRot：偏航 0 = 朝南 +Z，俯仰正 = 往下看）
//!   client --world-preset <id>  不读存档的世界（自测、跑分）用这个世界预设，如 minecraft:normal；种子用 --seed
//!   client --vsync              垂直同步
//!   client --bench 10           基准：等视距内全部加载完，原地快速转视角 10 秒（含瞬间 180° 转身），写报告后退出
//!   client --no-java            不跑没有移植版的 Java 模组 jar（兼容桥）
//!   client --no-minimap         不画小地图（对比用）
//!   client --no-occlusion       关掉遮挡剔除（对比用）
//!   client --ui-test <页面>     直接打开某个菜单页面（title、options、video、keys…；in:pause 这样写是在世界里打开），截图检查用
//!   编译时加 `--features tracy` 可以用 Tracy 看函数级耗时。

extern crate game;
mod border;
mod boxes;
mod shaderpacks;
mod skins;
mod ships;
mod cc_hand;
mod cc_audio;
mod bplines;
mod ieanim;
mod ieoverlay;
mod beside;
mod beside_play;
mod camera;
mod far;
mod conveyor;
mod pipe;
mod coresample;
mod grilling;
mod tavern;
mod kgrack;
mod late;
mod latency;
mod painter;
mod render_thread;
mod uploads;
mod manual;
mod survey;
mod projector;
mod hooks;
mod java_mods;
mod modclient;
mod modconfig;
mod screens;
mod stagelines;
mod ui_play;
mod parity_play;
mod account_play;
mod accept_play;
mod multiplayer_play;
mod uiwire;
mod commands;
mod component;
mod tick_rate;
mod vanilla_commands;
mod modworld;
mod modblockentity;
mod panel;
mod timeline;
mod stars;
mod interact;
mod command_play;
mod interaction_play;
mod bridge_furniture;
mod bridge_penguin;
mod bridge_play;
#[cfg(test)]
mod testkit;
#[cfg(test)]
mod scenario_world_rules;
#[cfg(test)]
mod scenario_net_display;
#[cfg(test)]
mod scenario_net_hud;
#[cfg(test)]
mod scenario_net_text;
#[cfg(test)]
mod scenario_tick_rate;
#[cfg(test)]
mod ui_stage;
#[cfg(test)]
mod scenario_mod_client_events;
#[cfg(test)]
mod scenario_mod_screens;
#[cfg(test)]
mod scenario_mod_client_tick;
#[cfg(test)]
mod scenario_mod_gui_layers;
#[cfg(test)]
mod scenario_mod_key_modifiers;
#[cfg(test)]
mod scenario_mod_level_stage;
#[cfg(test)]
mod scenario_mod_language;
#[cfg(test)]
mod scenario_mousetweaks_config_screen;
#[cfg(test)]
mod scenario_mod_events;
#[cfg(test)]
mod scenario_mod_worldgen_save;
#[cfg(test)]
mod scenario_content_registry;
#[cfg(test)]
mod scenario_block_behavior;
#[cfg(test)]
mod scenario_mod_attachments;
#[cfg(test)]
mod scenario_mod_resources;
#[cfg(test)]
mod scenario_mcwwindows;
#[cfg(test)]
mod scenario_item_behavior;
#[cfg(test)]
mod scenario_item_actions_eat;
#[cfg(test)]
mod scenario_item_actions_pilots;
#[cfg(test)]
mod scenario_item_actions_use;
#[cfg(test)]
mod scenario_ls_spooky_foods;
mod play_eat;
mod play_effects;
#[cfg(test)]
mod scenario_incontrol_rules;
#[cfg(test)]
mod scenario_entity_types;
#[cfg(test)]
mod scenario_waddles;
#[cfg(test)]
mod scenario_client_extensions;
#[cfg(test)]
mod scenario_client_render_extensions;
#[cfg(test)]
mod scenario_carryon;
#[cfg(test)]
mod scenario_appleskin;
#[cfg(test)]
mod scenario_mousetweaks;
#[cfg(test)]
mod scenario_block_entity;
#[cfg(test)]
mod scenario_mcwfurnitures;
#[cfg(test)]
mod scenario_interaction_events;
#[cfg(test)]
mod scenario_interaction_events_speed;
#[cfg(test)]
mod scenario_interaction_events_life;
#[cfg(test)]
mod scenario_world_access;
#[cfg(test)]
mod scenario_interaction_events_items;
#[cfg(test)]
mod scenario_mod_payloads;
#[cfg(test)]
mod scenario_player_data;
#[cfg(test)]
mod scenario_player_movement;
#[cfg(test)]
mod scenario_net_mounts;
#[cfg(test)]
mod scenario_save_mods;
#[cfg(test)]
mod scenario_mod_effects;
#[cfg(test)]
mod scenario_mod_entity_ai;
#[cfg(test)]
mod scenario_carryon_hit;
#[cfg(test)]
mod scenario_mod_particles;
mod particles;
#[cfg(test)]
mod scenario_mod_menus;
#[cfg(test)]
mod scenario_bridge_seat;
#[cfg(test)]
mod scenario_mod_block_entity;
#[cfg(test)]
mod scenario_mod_block_entity_renderer;
#[cfg(test)]
mod scenario_mod_config;
#[cfg(test)]
mod scenario_game_directory;
#[cfg(test)]
mod scenario_log_file;
#[cfg(test)]
mod scenario_carryon_config;
#[cfg(test)]
mod scenario_polymorph;
#[cfg(test)]
mod scenario_mousetweaks_config;
#[cfg(test)]
mod scenario_mod_commands;
#[cfg(test)]
mod scenario_chat_commands;
#[cfg(test)]
mod scenario_carryon_command;
#[cfg(test)]
mod scenario_commands_terrain_save;
#[cfg(test)]
mod scenario_vanilla_commands;
#[cfg(test)]
mod scenario_allow_commands;
#[cfg(test)]
mod scenario_world_options;
#[cfg(test)]
mod scenario_world_seed;
#[cfg(test)]
mod scenario_world_generator;
#[cfg(test)]
mod scenario_earth_mod;
#[cfg(test)]
mod scenario_earth_map;
#[cfg(test)]
mod scenario_vanilla_features;
#[cfg(test)]
mod scenario_vanilla_spawn;
#[cfg(test)]
mod scenario_translucent_sorting;
#[cfg(test)]
mod scenario_mod_fluids;
#[cfg(test)]
mod scenario_mod_recipes;
#[cfg(test)]
mod scenario_game_authority;
#[cfg(test)]
mod scenario_game_authority_save;
#[cfg(test)]
mod scenario_game_authority_trace;
#[cfg(test)]
mod scenario_menu_actions_trace;
#[cfg(test)]
mod scenario_game_tick_trace;
#[cfg(test)]
mod scenario_entity_sync_trace;
#[cfg(test)]
mod scenario_game_mods_trace;
#[cfg(test)]
mod scenario_game_tick;
#[cfg(test)]
mod scenario_global_state;
#[cfg(test)]
mod scenario_embedded_server;
#[cfg(test)]
mod scenario_entity_sync;
#[cfg(test)]
mod scenario_world_objects_sync;
#[cfg(test)]
mod scenario_gen_delta;
#[cfg(test)]
mod scenario_remote_far;
#[cfg(test)]
mod scenario_gen_handshake;
#[cfg(test)]
mod scenario_interest_management;
#[cfg(test)]
mod scenario_player_sync;
#[cfg(test)]
mod scenario_net_commands;
#[cfg(test)]
mod scenario_net_block_effects;
#[cfg(test)]
mod scenario_net_maps;
#[cfg(test)]
mod scenario_net_effects;
#[cfg(test)]
mod scenario_player_state;
#[cfg(test)]
mod scenario_net_inventory;
#[cfg(test)]
mod scenario_chunk_sync;
#[cfg(test)]
mod scenario_chunk_replica;
#[cfg(test)]
mod scenario_block_entity_sync;
#[cfg(test)]
mod scenario_effortless;
#[cfg(test)]
mod scenario_menu_actions;
#[cfg(test)]
mod scenario_account_screen;
#[cfg(test)]
mod scenario_player_experience;
#[cfg(test)]
mod scenario_player_skin;
#[cfg(test)]
mod scenario_multiplayer;
#[cfg(test)]
mod scenario_beside;
#[cfg(test)]
mod scenario_server_packs;
#[cfg(test)]
mod scenario_remote_world;
#[cfg(test)]
mod scenario_payloads_net;
#[cfg(test)]
mod scenario_net_screens;
#[cfg(test)]
mod scenario_net_computers;
#[cfg(test)]
mod scenario_cc_typing;
#[cfg(test)]
mod scenario_net_id_tables;
mod modeswitch;
mod modkeys;
mod sound;
use game::inventory;
mod curio;
mod warborn;
mod options;
mod multiplayer;
mod replica;
#[allow(dead_code)] // 有几个只有测试用
mod predict;
#[cfg(test)]
mod scenario_block_prediction;
#[cfg(test)]
mod scenario_lag_compensation;
#[cfg(test)]
mod scenario_lan_guests;
#[cfg(test)]
mod scenario_net_wiring;
mod logfile;
mod paths;
mod packswap;
mod packs_view;
mod gui;
mod fx;
mod fireworks;
use server::world::save;
mod session;
mod entities;
mod foliage;
mod front;
mod glass;
mod outline;
mod hand;
mod live;
mod display_entities;
mod map;
mod lids;
mod home;
mod clips;
mod mobs;
mod modmobs;
mod entities_view;
mod ambient;
mod weather;
mod terrain_play;
mod structure_view;
mod commands_terrain_view;
mod roofs_view;
mod terrain_view;
mod shader_view;
mod tint;
mod things;
mod blockitem;
mod be_play;
mod fluid_play;
mod action_play;
mod play_ai;
mod worldgen_play;
mod player_model;
mod people;
mod people_view;
mod cracks_view;
mod parkour;
mod camctl;
#[cfg(test)]
mod scenario_camera_controller;
mod guns;
mod effortless;
mod chat_commands;
mod dialogs;
#[cfg(test)]
mod scenario_dialog;
mod backpack;
mod iedyn;
mod mekdyn;
mod iewire;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use ::game::PlayerAct;
use ::game::menu::{Port, UiAct, UiOut};
use camera::Controller;
use gui::menu::{Cmd, Menu, NewWorld, Page};
use options::{Act, Bind, Opt, Options};
use sim::player::GameMode;
use gfx::{FrameInput, PresentPolicy, TerrainMesh};
use profile::FrameStats;
use serde::Serialize;
use front::Quit;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window};
use world::lod::{LodEvent, LodStreamer};
use world::stream::{Event, Streamer};

const SKY: [f32; 3] = [0.52, 0.68, 0.92];

struct Args {
    vsync: bool,
    bench: Option<f32>,
    out: Option<PathBuf>,
    view: Option<i32>,
    seed: i64,
    occlusion: bool,
    minimap: bool,
    lod: Option<u32>,
    jar: Option<PathBuf>,
    /// 起始位置和朝向（度）：x y z yaw pitch
    start: Option<[f64; 5]>,
    /// 测试：自动按住 W（加 Ctrl 疾跑）走 5 秒，打印实际速度后退出。
    /// 跑分用：视野、离地多高、窗口多大。
    fov: Option<f32>,
    eye: f64,
    size: (u32, u32),
    test_walk: bool,
    /// 飞行测试：加载完后每秒飞多少格（朝北偏东，飞 10 秒）。
    fly: Option<f64>,
    test_edit: bool,
    /// 跑分时送假的鼠标位移，量输入延迟（`latency.rs`）。
    test_mouse: bool,
    ui_test: Option<String>,
    /// 没有存档时用真实地球：纬度,经度。
    earth: Option<(f64, f64)>,
    /// `--world-preset <id>`：不读存档、也不是新建时用这个世界预设（如 `minecraft:normal`）。
    world_preset: Option<String>,
    /// 固定时间（刻，停住）和指定预设（不读、不写“上次”），截图对比用。
    time: Option<f64>,
    preset: Option<String>,
    /// 窗口开在屏幕外、不抢焦点（自动截图用）。
    offscreen: bool,
    /// 和 --offscreen 一起用：照常进标题画面、读写设置、限帧（测这些用）。
    normal: bool,
    /// 世界名（saves/<名字>）；自动测试默认不读写存档，除非明确给了名字。
    world: Option<String>,
    /// 单人的服务端在自己的线程上（openspec 变更 server-thread）；还不是默认的。
    server_thread: bool,
    /// 测试、基准：加载完后在相机周围放这么多艘随机船（phys）；phys_sea = 放在相机脚下的水面上，否则从空中落下。
    phys_ships: Option<usize>,
    phys_sea: bool,
    /// 用 run/shaderpacks/ 里的哪个光影包。
    shaderpack: Option<String>,
    /// `--datapack <目录、zip 或 jar>`（可以写几次）：除了模组 jar 和世界的 `datapacks` 目录，结构另外从这些包读。
    datapacks: Vec<PathBuf>,
}

impl Args {
    /// 不读存档、也不是新建时的世界预设和它的设置：`--world-preset`，其次 `--earth`，都没有是超平坦。
    fn world(&self) -> (&str, Option<serde_json::Value>) {
        match (&self.world_preset, self.earth) {
            (Some(id), _) => (id, None),
            (None, Some((lat, lon))) => ("rmc:earth", Some(serde_json::json!({ "lat": lat, "lon": lon, "scale": 5.0 }))),
            (None, None) => ("minecraft:flat", None),
        }
    }
}

/// `--mods <id,id,…>`：只装这些模组（跑分、测试对照"不装某个模组"用，specs/mod-loading）。要在装模组之前读，
/// 所以不放进 [`parse_args`]。
fn mods_arg() -> Option<String> {
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--mods" {
            return Some(it.next().unwrap_or_default());
        }
    }
    None
}

/// `--mods` 后面的模组 id 列表（逗号分隔）。一个 id 都没有（参数在命令行末尾、写成 `--mods ""`）时报错：
/// 什么都不装又不提示，跑分对照时容易测错对象。
fn parse_mods(s: &str) -> Result<Vec<&str>, String> {
    let v: Vec<&str> = s.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if v.is_empty() {
        return Err("--mods 后面要跟模组 id，用逗号分隔（例如 --mods incontrol）".into());
    }
    Ok(v)
}

fn parse_args() -> Args {
    let mut a = Args { fov: None, eye: 87.0, size: (1600, 900), vsync: false, bench: None, out: None, view: None, seed: 12345, occlusion: true, minimap: true, lod: None, jar: None, start: None, test_walk: false, fly: None, test_edit: false, test_mouse: false, ui_test: None, time: None, preset: None, offscreen: false, normal: false, world: None, earth: None, world_preset: None, server_thread: false, phys_ships: None, phys_sea: false, shaderpack: None, datapacks: Vec::new() };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--vsync" => a.vsync = true,
            "--bench" => a.bench = it.next().and_then(|s| s.parse().ok()).or(Some(10.0)),
            "--fov" => a.fov = it.next().and_then(|s| s.parse().ok()),
            "--eye" => a.eye = it.next().and_then(|s| s.parse().ok()).unwrap_or(87.0),
            "--size" => a.size = it.next().and_then(|s| s.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))).unwrap_or((1600, 900)),
            "--out" => a.out = it.next().map(PathBuf::from),
            "--view" => a.view = it.next().and_then(|s| s.parse().ok()),
            "--earth" => a.earth = it.next().and_then(|s| s.split_once(',').and_then(|(a, o)| Some((a.parse().ok()?, o.parse().ok()?)))),
            "--world-preset" => a.world_preset = it.next(),
            "--seed" => a.seed = it.next().and_then(|s| s.parse().ok()).unwrap_or(12345),
            "--no-minimap" => a.minimap = false,
            "--no-occlusion" => a.occlusion = false,
            "--test-walk" => a.test_walk = true,
            "--fly" => a.fly = it.next().and_then(|v| v.parse().ok()),
            "--test-edit" => a.test_edit = true,
            "--test-mouse" => a.test_mouse = true,
            "--ui-test" => a.ui_test = it.next(),
            "--time" => a.time = it.next().and_then(|s| s.parse().ok()),
            "--preset" => a.preset = it.next(),
            "--world" => a.world = it.next(),
            "--server-thread" => a.server_thread = true,
            // 启动时 mods_arg、modconfig、paths、logfile 已经读过
            "--mods" | "--config" | "--game-dir" | "--log" => drop(it.next()),
            // 启动时 java_mods::options 已经读过
            "--no-java" => {}
            "--phys-ships" => a.phys_ships = it.next().and_then(|s| s.parse().ok()),
            "--phys-sea" => a.phys_sea = true,
            "--shaderpack" => a.shaderpack = it.next(),
            "--datapack" => a.datapacks.extend(it.next().map(PathBuf::from)),
            "--offscreen" => a.offscreen = true,
            "--normal" => a.normal = true,
            "--lod" => a.lod = it.next().and_then(|s| s.parse().ok()).map(|l: u32| l.min(7)),
            "--jar" => a.jar = it.next().map(PathBuf::from),
            "--start" => {
                let v: Vec<f64> = (0..5).filter_map(|_| it.next().and_then(|s| s.parse().ok())).collect();
                if v.len() == 5 {
                    a.start = Some([v[0], v[1], v[2], v[3], v[4]]);
                }
            }
            other => eprintln!("忽略未知参数：{other}"),
        }
    }
    if a.world_preset.is_none() && a.ui_test.as_deref().is_some_and(|t| t.starts_with("terrain:")) {
        a.world_preset = Some(terrain_view::PRESET.into());
    }
    structure_view::prepare(&mut a);
    commands_terrain_view::prepare(&mut a);
    roofs_view::prepare(&mut a);
    let _ = session::EXTRA_PACKS.set(a.datapacks.clone());
    terrain_play::prepare(&mut a);
    beside_play::prepare(&mut a);
    parity_play::prepare(&a);
    account_play::prepare(&a);
    shader_view::prepare(&mut a);
    // 这些视图看的就是远处；远景默认是关的，不跟着设置走
    if a.ui_test.as_deref().is_some_and(|t| ["terrain:", "terrain-play", "structure:", "shaderpack:"].iter().any(|p| t.starts_with(p))) {
        a.view.get_or_insert(16);
        a.lod.get_or_insert(7);
    }
    a
}

#[derive(Serialize, Default)]
struct TurnStats {
    avg_draws: f32,
    avg_faces_drawn: f32,
    avg_in_frustum: f32,
    avg_occluded: f32,
    /// 单帧第二遍补画的最多区段命令数（转身后当帧新露出来的）。
    max_phase2_draws: u32,
}

#[derive(Serialize)]
struct BenchReport {
    unix_time: u64,
    gpu: String,
    driver: String,
    present_mode: String,
    resolution: (u32, u32),
    view_distance: i32,
    lod_levels: u32,
    /// 远景最远能看到的距离（格）。
    lod_reach_blocks: f32,
    lod_tiles: usize,
    occlusion: bool,
    /// 启动到第一帧。`--bench` 直接进世界，第一帧就在世界里。
    startup_ms: f32,
    /// 进世界：打开世界（读存档、建世界）的耗时，加上从"世界打开完、渲染器也就绪"到进世界后第一帧（见 `App::enter`）。
    enter_ms: f32,
    /// 视距内全部生成、网格化、上传完的耗时（从第一帧算起）。
    load_ms: f32,
    resident_sections: u32,
    resident_faces: u64,
    face_memory_mb: f32,
    measured_s: f32,
    topology: jobs::Topology,
    summary: profile::Summary,
    turning: TurnStats,
    /// 船（phys）：个数、物理每步耗时（毫秒）。
    ships: usize,
    phys_step_ms: f32,
    latency: latency::Report,
}

#[derive(PartialEq)]
enum BenchPhase {
    Loading,
    Measuring(Instant),
    Done,
}

struct App {
    args: Args,
    options: Options,
    /// 基准、自测、屏幕外运行：不读写设置和存档、不限帧、不自动暂停。
    automated: bool,
    packs: shaderpacks::Loader,
    /// 换资源包走到哪一步（`packswap.rs`）。
    swap: packswap::Swap,
    /// 换资源包的视图（`--ui-test packs:swap`，见 `packs_view.rs`）走到哪一步。
    packs_play: Option<packs_view::Play>,
    /// 皮肤大图；没有官方 jar 时没有。
    wardrobe: Option<skins::Wardrobe>,
    /// 拿枪的手现在用的皮肤。
    own_skin: Option<Arc<account::Image>>,
    /// 别的玩家这一帧的外观。
    looks: people::Looks,
    pools: Arc<jobs::Pools>,
    /// 现在的视距和远景级数（设置里的，命令行可以盖过）。
    view: i32,
    lod_levels: u32,
    in_world: bool,
    /// 世界显示的名字和种子。
    world_name: String,
    seed: i64,
    /// 标题画面、暂停、设置。
    menu: Option<Menu>,
    panorama: std::sync::mpsc::Receiver<gfx::Panorama>,
    /// 全景图转到哪了（度）。
    spin: f32,
    /// 按着的键（关掉界面时补上移动键）。
    pressed: HashSet<Bind>,
    hide_gui: bool,
    wheel_acc: f64,
    music_acc: f32,
    /// 界面事件和模组界面（mod-client-events），以及世界不走刻时客户端每刻事件攒的时间。
    ui: screens::Ui,
    ui_acc: f64,
    /// 要截图的菜单页已经画了几帧。
    page_frames: u32,
    last_input: Instant,
    latency: latency::Meter,
    next_frame: Instant,
    cursor: winit::window::CursorIcon,
    ime_on: bool,
    /// 从哪一刻开始算加载耗时。
    load_from: Option<Instant>,
    process_start: Instant,
    topo: jobs::Topology,
    streamer: Streamer,
    save: Option<save::Save>,
    /// 不长自然植被的列（老存档里动过的地方）。
    bare: Vec<(i32, i32)>,
    herd: Option<mobs::Herd>,
    maps: things::Maps,
    /// 世界地图、小地图、路标。
    map: map::Map,
    last_save: Instant,
    lod: LodStreamer,
    /// 后台线程在烘焙方块和物品；开窗口以后来取。
    assets: Option<std::thread::JoinHandle<Loaded>>,
    animations: Vec<assets::bake::Animation>,
    /// 动画贴图走到第几刻。
    anim_tick: u64,
    /// 半透明方块的面。
    glass: glass::Glass,
    tint: tint::ClimateTint,
    window: Option<Window>,
    renderer: Option<painter::Painter>,
    camera: Controller,
    walk_start: Option<(Instant, glam::DVec3)>,
    flight: Option<Flight>,
    walk_ticks: u64,
    /// `--ui-test` 的自动截图已经要过了（一帧追几刻时第 60 刻会被跳过，所以按"到了没有"判断，只要一次）。
    shot_asked: bool,
    walk_max_dt: f32,
    frozen_cull: Option<gfx::Camera>,
    occlusion: bool,
    grabbed: bool,
    /// 还没发给渲染线程的地形改动。
    pending: uploads::Uploads,
    /// 和主线程的交接（render-thread D8）。
    line: front::Line,
    /// 收到的鼠标位移加起来：`line.mouse` 里比它多的是还没轮到的，渲染线程录制前补上（render-thread D5）。
    moved: [f64; 2],
    /// 船（phys）：物理线程、网格、每帧变换。
    ships: ships::Ships,
    /// 放了船的基准：什么时候放的、几艘（都出好网格再开始测）。
    ship_bench: Option<(Instant, usize)>,
    /// 卸载了但画面上还留着的列：剩下哪些区段。
    linger: world::fast::Map<(i32, i32), Vec<i32>>,
    last_col: (i32, i32),
    /// 连着别的服务器时的远处。
    far: far::Far,
    /// 方块实体递到第几刻了。
    shown_tick: u64,
    /// 显卡上的光照从哪个高度起（往上 256 格）。
    light_window: i32,
    stats: FrameStats,
    turn_acc: (f64, f64, f64, f64, u32, u32),
    last_frame: Option<Instant>,
    last_sim: Option<Instant>,
    first_present: Option<Instant>,
    load_done: Option<f32>,
    bench: BenchPhase,
    title_timer: Instant,
    title_frames: u32,
    startup_ms: f32,
    /// 正在进的世界：打开用了多少毫秒、什么时候打开完。进世界后第一帧算出 `enter_ms` 后清掉。
    enter: Option<(f32, Instant)>,
    /// 渲染器建好的时刻（`--bench` 直接进世界时，世界在建窗口之前就打开了，要等它）。
    ready_at: Option<Instant>,
    enter_ms: f32,
    error: Option<String>,
    egui_ctx: egui::Context,
    egui_state: Option<egui_winit::State>,
    panel_open: bool,
    panel: panel::PanelState,
    app_start: Instant,
    /// 方块光闪烁（原版 LightmapRenderStateExtractor.tick，每游戏刻更新）：(值, 上次更新的刻, 随机数状态)
    flicker: (f32, i64, u64),
    rain_fog: f32,
    tread: foliage::Tread,
    fells: foliage::Fells,
    jitter_index: u32,
    /// 声音、粒子、掉落物。
    fx: fx::Fx,
    /// 游戏界面（快捷栏、物品栏）。
    gui: Option<gui::Gui>,
    /// 上次翻开的工程师手册（ManualScreen.lastActiveManual：再打开还在那一页）。
    manual: Option<Box<manual::Manual>>,
    /// 修饰键（界面里 Shift 点、Ctrl+Q）。
    shift: bool,
    ctrl: bool,
    alt: bool,
    /// --test-edit：(次数, set_block 最长 ms, 最长一帧 ms, 开始时刻)
    edit_test: (u32, f32, f32, Option<Instant>),
    /// 轻松建造自测：第一下点在第几刻。
    eff_test: Option<u64>,
    /// 窗户试玩（`--ui-test windows-play:*`）走到哪一步。
    win_play: Option<WinPlay>,
    /// 企鹅试玩（`--ui-test entities-play:*`，mod-entities 10.3）走到哪一步。
    ent_play: Option<entities_view::EntPlay>,
    /// 吃东西试玩（`--ui-test item-be-play:eat`）走到哪一步。
    eat_play: Option<play_eat::EatPlay>,
    /// 效果和粒子的视图、试玩（`--ui-test effects:show`、`effects-play:*`）走到哪一步。
    effects_play: Option<play_effects::EffectsPlay>,
    /// 柜台试玩（`--ui-test item-be-play:<open|dig>`，见 `be_play.rs`）走到哪一步。
    be_play: Option<be_play::BePlay>,
    /// 流体试玩（`--ui-test fluids-play:*`，见 `fluid_play.rs`）走到哪一步。
    fluid_play: Option<fluid_play::FluidPlay>,
    /// 物品使用试玩（`--ui-test item-actions-play:*`，见 `action_play.rs`）走到哪一步。
    action_play: Option<action_play::ActionPlay>,
    /// 会打人的生物试玩（`--ui-test ai-play:*`，见 `play_ai.rs`）走到哪一步。
    ai_play: Option<play_ai::AiPlay>,
    /// 地物试玩（`--ui-test worldgen:*`，见 `worldgen_play.rs`）走到哪一步。
    worldgen_play: Option<worldgen_play::WorldgenPlay>,
    /// 原版地形试玩（`--ui-test terrain-play:vanilla`，见 `terrain_play.rs`）走到哪一步。
    terrain_play: Option<terrain_play::TerrainPlay>,
    /// 单人的服务端在自己的线程上时的试玩（`--ui-test beside:<哪一个>`，见 `beside_play.rs`）。
    beside_play: Option<beside_play::BesidePlay>,
    /// 结构视图看的那个结构（`--ui-test structure:…`）。
    structure_view: Option<structure_view::Target>,
    /// 地形命令视图放的东西（`--ui-test commands:terrain`）。
    commands_terrain: Option<commands_terrain_view::Shown>,
    roofs: Option<roofs_view::Shown>,
    /// 换光影包的视图（`--ui-test shaderpack:switch`，见 `shader_view.rs`）走到哪一步。
    shader_switch: Option<shader_view::Switch>,
    /// 交互试玩（`--ui-test interaction-play:*`，mod-interaction-events）走到哪一步。
    inter_play: Option<interaction_play::Play>,
    /// `--ui-test commands:<名字>`（除 show 以外）的进度。
    cmd_play: Option<command_play::Play>,
    /// 界面试玩（`--ui-test ui-play:…`）。
    ui_play: Option<ui_play::Play>,
    /// 光影包选项的视图（`--ui-test shaderpack:options`，见 `shader_view.rs`）走到哪一步。
    options_play: Option<shader_view::OptionsPlay>,
    /// 五处照原版对齐的试玩（`--ui-test parity:<哪一个>`，见 `parity_play.rs`）。
    parity_play: Option<parity_play::ParityPlay>,
    /// 账号试玩（`--ui-test account:<哪一个>`，见 `account_play.rs`）。
    account_play: Option<account_play::AccountPlay>,
    /// 多人界面试玩（`--ui-test multiplayer:<哪一个>`，见 `multiplayer_play.rs`）。
    multiplayer_play: Option<multiplayer_play::MultiplayerPlay>,
    /// 联机总验收的遥控（`--ui-test accept:<名字>`，见 `accept_play.rs`）。
    accept_play: Option<accept_play::AcceptPlay>,
    /// 兼容桥的测试视图（`--ui-test bridge:show`、`bridge-play:*`，见 `bridge_play.rs`）走到哪一步。
    bridge_play: Option<bridge_play::BridgePlay>,
    /// 家具的测试场景：过一会儿打开哪个界面。
    home_open: Option<sim::uses::Menu>,
    /// F3：左上角显示帧率。
    show_fps: bool,
    /// 按着 F3 用过别的键：松开时不切帧率显示。
    debug_used: bool,
    fps_shown: f32,
    gpu_shown: f32,
}

const DEFAULT_WORLD: &str = "默认世界";
/// 自动存档间隔（秒）。
const AUTOSAVE_SECS: u64 = 20;
const LAST_PRESET: &str = "上次";

/// 飞行测试的记录。
struct Flight {
    from: Instant,
    ahead: f64,
    blind: f64,
    frames: Vec<f32>,
}

/// 交给显卡的一列光照。
struct LightRows(std::sync::Arc<world::light::ColumnLight>);

impl gfx::LightSource for LightRows {
    fn row(&self, z: usize, y: i32, out: &mut [u16]) {
        for (x, v) in out.iter_mut().enumerate() {
            *v = self.0.get(x, y, z);
        }
    }
}

fn light_upload(col: [i32; 2], l: std::sync::Arc<world::light::ColumnLight>, window: i32) -> gfx::LightColumn {
    gfx::LightColumn { col, window, source: std::sync::Arc::new(LightRows(l)) }
}

impl App {
    /// 相机上下走远了：光照换一段高度，全部重传。
    fn move_light_window(&mut self) {
        let y = self.camera.game.player.pos.y as i32;
        let height = self.streamer.height();
        let (bottom, top) = (height.min_y(), height.end() - gfx::lightvol::HEIGHT as i32);
        if (112..240).contains(&(y - self.light_window)) || (self.light_window == bottom && y < bottom + 112) || (self.light_window == top && y >= top) {
            return;
        }
        let w = ((y - 144).div_euclid(64) * 64).clamp(bottom, top);
        if w != self.light_window {
            self.light_window = w;
            self.pending.clear_lights();
            self.pending.lights.extend(self.streamer.lights().into_iter().map(|(c, l)| light_upload(c, l, w)));
        }
    }

    /// 区块数据的变化经连接到副本，再交给光照和网格：画面从这里往后只看到副本有的（openspec 变更 chunk-replica D2）。
    fn deliver_chunks(&mut self) {
        let c = &mut self.camera;
        self.streamer.light_others();
        c.local.look(&c.game, self.streamer.near(), guest_view(&self.streamer));
        // 画成别的方块的格子先交：同一批方块变化里重做网格时就要用
        for (p, id) in c.game.lv.cover_changes.drain() {
            self.streamer.cover(p.to_array(), id);
        }
        // 要在收包之前取，见 `server::integrated::Extras`
        let extras = c.local.beside.as_ref().map(|b| b.take()).unwrap_or_default();
        let changes = c.local.chunks(&mut self.streamer.store, &mut c.replica);
        // 要把世界里的方块实体全比一遍，所以一帧里没走刻、区块也没变就不比
        if !changes.is_empty() || std::mem::replace(&mut self.shown_tick, c.game.ticks) != c.game.ticks {
            c.local.block_entities(&c.game, &self.streamer.store, &mut c.replica);
        }
        // 服务器的地形这边算不出气候，随整列发来（openspec 变更 remote-world）
        let mut climates = Vec::new();
        if c.remote() {
            climates.extend(changes.iter().filter_map(|c| if let world::chunks::Change::Load(k, _) = c { Some(*k) } else { None }));
            if c.local.beside.is_some() {
                // 改过哪里由 `extras` 说
                c.replica.chunk.learned.clear();
            } else if let Some(terrain) = self.far.frame(&mut self.streamer, &mut self.lod, &mut c.replica, &changes, self.lod_levels) {
                self.tint = tint::ClimateTint::new(&terrain);
                self.map.looks_changed();
            }
        }
        self.streamer.receive(changes);
        for k in climates {
            if let Some(climate) = self.camera.replica.chunk.climate(k.0, k.1) {
                self.streamer.store.set_climate(k, climate);
            }
        }
        self.use_extras(extras);
        // 这一帧到这里发的包，叫它现在就办
        if let Some(b) = &self.camera.local.beside {
            b.wake();
        }
    }

    fn pump_world(&mut self) {
        // 前几帧交出去的网格，不在队里的就是已经到显卡上了
        if self.lod.awaiting()
            && let Some(r) = &self.renderer
        {
            let waiting = r.waiting(&self.pending);
            self.lod.landed(|k| !waiting.contains(&k));
        }
        let cam_col = self.camera.column();
        let pos = self.camera.game.player.pos;
        // 水平速度（格/秒）：往前多加载。瞬移那一下不算
        let d = (pos - self.camera.game.player.old_pos).with_y(0.0) * 20.0;
        let d = if d.length() < 4000.0 { d } else { glam::DVec3::ZERO };
        let speed = (d.x, d.z);
        if cam_col != self.last_col {
            self.last_col = cam_col;
            self.lod.moved_column();
            self.fetch_ahead(pos, d);
        }
        self.streamer.set_forced(self.camera.game.lv.forced_columns());
        if self.renderer.as_mut().is_some_and(|r| self.packs.poll(r, false)) {
            self.streamer.remesh();
        }
        self.shader_switch_frame();
        self.streamer.others = self.camera.local.server.guest_views(&self.camera.game, guest_view(&self.streamer)).iter().map(|g| world::stream::Center { col: g.1.center, speed: (0.0, 0.0) }).collect();
        self.streamer.update_data(cam_col, speed);
        self.deliver_chunks();
        self.streamer.update_view(cam_col, speed);
        self.streamer.far_tops(self.lod_reach() as i32);
        self.move_light_window();
        let mut incoming = Vec::new();
        let mut removed = Vec::new();
        for ev in self.streamer.mesh.events.drain(..) {
            match ev {
                Event::Mesh(m) => {
                    let p = m.pos;
                    if let Some(ys) = self.linger.get_mut(&(p[0], p[2])) {
                        ys.retain(|y| *y != p[1]);
                    }
                    self.glass.set(p, m.translucent);
                    if m.faces.is_empty() {
                        removed.push([0, p[0], p[1], p[2]]);
                    } else {
                        incoming.push(TerrainMesh { key: [0, p[0], p[1], p[2]], origin: [p[0] * 16, p[1] * 16, p[2] * 16], scale: 0, faces: m.faces, counts: m.counts, body: 0, light: None });
                    }
                }
                Event::Remove(p) => {
                    self.glass.set(p, Vec::new());
                    removed.push([0, p[0], p[1], p[2]]);
                }
                Event::Ready([x, z]) => {
                    self.lod.near_ready(x, z);
                    // 卸载后还没拿掉又回来了：旧网格里多出来的拿掉
                    for y in self.linger.remove(&(x, z)).unwrap_or_default() {
                        self.glass.set([x, y, z], Vec::new());
                        removed.push([0, x, y, z]);
                    }
                }
                Event::Unload([x, z], ys) => self.linger.entry((x, z)).or_default().extend(ys),
                Event::Light(c, l) => self.pending.lights.push_back(light_upload(c, l, self.light_window)),
            }
        }
        // 改方块产生的网格/光照：插到队首，本帧就传。
        let urgent: Vec<Event> = self.streamer.mesh.urgent.drain(..).collect();
        if !urgent.is_empty() {
            let mut front_meshes = Vec::new();
            let mut front_lights = Vec::new();
            let mut gone = Vec::new();
            for ev in urgent {
                match ev {
                    Event::Mesh(m) => {
                        let p = m.pos;
                        self.glass.set(p, m.translucent);
                        if m.faces.is_empty() {
                            let k = [0, p[0], p[1], p[2]];
                            front_meshes.retain(|m: &TerrainMesh| m.key != k);
                            gone.push(k);
                        } else {
                            front_meshes.push(TerrainMesh { key: [0, p[0], p[1], p[2]], origin: [p[0] * 16, p[1] * 16, p[2] * 16], scale: 0, faces: m.faces, counts: m.counts, body: 0, light: None });
                        }
                    }
                    Event::Remove(p) => {
                        self.glass.set(p, Vec::new());
                        let k = [0, p[0], p[1], p[2]];
                        front_meshes.retain(|m: &TerrainMesh| m.key != k);
                        gone.push(k);
                    }
                    Event::Ready(_) | Event::Unload(..) => {}
                    Event::Light(c, l) => front_lights.push(light_upload(c, l, self.light_window)),
                }
            }
            self.pending.push_front(gone, front_meshes, front_lights);
        }
        for (x, z, h, id) in self.streamer.store.top_changes.drain(..) {
            self.lod.top_changed(x, z, h, id);
        }
        // 刚生成的列里结构带的生物：引擎有的放一只、不会走远就消失，没有的跳过计数
        for m in self.streamer.store.spawned.drain(..) {
            let game = &mut self.camera.game;
            match world::Identifier::parse(&m.id).ok().and_then(sim::mob::kind_of) {
                Some(kind) => {
                    game.mobs.spawn(kind, m.pos.into(), false, false);
                    if let Some(mob) = game.mobs.list.last_mut() {
                        mob.set(sim::mob::flag::KEEP, true);
                    }
                }
                None => *game.absent_mobs.entry(m.id).or_default() += 1,
            }
        }
        if self.far_levels() > 0 || self.lod.tile_count() > 0 {
            self.lod.update((pos.x, pos.z), speed);
            for ev in self.lod.events.drain(..) {
                match ev {
                    LodEvent::Mesh(m) => {
                        let p = m.mesh.pos;
                        incoming.push(TerrainMesh {
                            key: [m.level as i32, p[0], p[1], p[2]],
                            origin: m.origin,
                            scale: m.h_log2 | m.v_log2 << 8 | m.level << 16,
                            faces: m.mesh.faces,
                            counts: m.mesh.counts,
                            body: 0,
                            light: None,
                        });
                    }
                    LodEvent::Remove(k) => removed.push(k),
                }
            }
        }
        // 卸载了的列等远景顶上再从画面里拿掉
        let (lod, glass) = (&mut self.lod, &mut self.glass);
        self.linger.retain(|&(x, z), ys| {
            let go = lod.near_leave(x, z);
            if go {
                for &y in ys.iter() {
                    glass.set([x, y, z], Vec::new());
                    removed.push([0, x, y, z]);
                }
            }
            !go
        });
        // 去重都用哈希集合一次扫完（以前逐个查找是 O(n²)，加载时一帧能卡几百毫秒）。
        self.pending.push(removed, incoming);
    }

    /// 交出去的网格都到显卡上了。
    pub(crate) fn meshes_landed(&self) -> bool {
        self.renderer.as_ref().is_some_and(|r| r.landed(&self.pending))
    }

    /// 飞行测试：匀速往前飞，记下前方加载到多远、脚下没加载的时间、帧时间。
    fn fly_test(&mut self, el: &Quit, now: Instant, dt: f32) {
        let Some(speed) = self.args.fly.filter(|_| self.load_done.is_some()) else { return };
        let p = &mut self.camera.game.player;
        let f = self.flight.get_or_insert_with(|| Flight { from: now, ahead: 0.0, blind: 0.0, frames: Vec::new() });
        let dir = glam::DVec3::new(0.6, 0.0, -0.8);
        p.pos += dir * speed * dt as f64;
        (p.old_pos, p.delta) = (p.pos, dir * speed / 20.0);
        (p.y_rot, p.x_rot) = ((-dir.x).atan2(dir.z).to_degrees() as f32, 20.0);
        let shown = |d: f64| {
            let q = p.pos + dir * d;
            self.streamer.meshed((q.x.floor() as i32) >> 4, (q.z.floor() as i32) >> 4)
        };
        let ahead = (0..(self.view - 1) * 4).take_while(|&i| shown(i as f64 * 4.0)).count() as f64 * 4.0;
        f.ahead += ahead * dt as f64;
        f.blind += if ahead == 0.0 { dt as f64 } else { 0.0 };
        f.frames.push(dt * 1000.0);
        let secs = (now - f.from).as_secs_f64();
        if secs >= 10.0 && self.args.ui_test.is_none() {
            f.frames.sort_by(f32::total_cmp);
            let n = f.frames.len();
            println!("飞行 {speed} 格/秒：前方平均加载到 {:.0} 格，脚下没加载 {:.0}%，平均 {:.0} 帧，最慢 1% 帧 {:.1} ms，最慢一帧 {:.1} ms", f.ahead / secs, f.blind / secs * 100.0, n as f64 / secs, f.frames[n * 99 / 100], f.frames[n - 1]);
            el.exit();
        }
    }

    /// 飞得快时，把前面几秒要经过的地方的地形数据先下好。
    fn fetch_ahead(&self, pos: glam::DVec3, v: glam::DVec3) {
        if v.length() < 40.0 {
            return;
        }
        let terrain = self.streamer.terrain().clone();
        self.pools.background.spawn(move || {
            for s in [2.0, 4.0, 6.0] {
                let p = pos + v * s;
                terrain.prefetch(p.x as i32 - 128, p.z as i32 - 128, 256);
            }
        });
    }

    /// 会动的贴图（海晶石、海带、营火……）：走到现在这一刻，返回内容变了的层。
    fn animate(&mut self) -> Vec<(u32, Vec<u8>)> {
        let now = (self.app_start.elapsed().as_secs_f64() * 20.0) as u64;
        let from = std::mem::replace(&mut self.anim_tick, now).max(now.saturating_sub(20));
        if from == now {
            return Vec::new();
        }
        let last = |a: &assets::bake::Animation| (from + 1..=now).rev().find_map(|t| a.at(t)).map(|px| (a.layer, px));
        self.animations.iter().filter_map(last).collect()
    }

    /// 推进世界一帧（菜单打开时停住），算出要画的东西。
    fn world_frame(&mut self, el: &Quit, now: Instant, dt: f32) -> (FrameInput, gfx::Environment) {
        let frozen = self.frozen();
        if let Some(b) = self.camera.local.beside.as_mut() {
            b.pause(frozen);
        }
        let dt = if frozen { 0.0 } else { dt };
        // 基准：加载完以后原地转视角（旁观模式，不受重力）。
        if let BenchPhase::Measuring(since) = self.bench {
            let t = (now - since).as_secs_f32();
            let snaps = (t / 0.5).floor();
            self.camera.game.player.y_rot = 120.0 * t + snaps * 180.0;
            self.camera.game.player.x_rot = 10.0 - (t * 1.7).sin() * 40.0;
        }
        // 界面自测：加载完以后塞些东西、打开界面（给截图检查用）。
        if let Some(mode) = self.args.ui_test.clone().filter(|m| Page::parse(m).is_none() && !m.starts_with("beside:"))
            && self.load_done.is_some()
            && self.edit_test.0 == 0
        {
            self.edit_test.0 = 1;
            use inventory::Stack;
            let inv = &mut self.camera.game.inv;
            inv.items[0] = Some(Stack::new(world::STONE, 64));
            inv.items[1] = Some(Stack::new(world::GRASS, 12));
            inv.items[2] = Some(Stack::new(world::DIRT, 1));
            inv.items[9] = Some(Stack::new(world::SAND, 30));
            inv.items[20] = Some(Stack::new(world::BEDROCK, 5));
            inv.offhand = Some(Stack::new(world::BEDROCK, 1));
            inv.selected = 1;
            let p = self.camera.game.player.pos;
            for k in 0..3 {
                let p = if mode == "scene" { glam::DVec3::new(0.5, 64.0, 0.5) } else { p };
                let at = glam::DVec3::new(p.x - 0.6 + k as f64 * 0.6, p.y + 1.0, p.z + 2.5);
                self.camera.game.drops.spawn_item(at, glam::DVec3::ZERO, Stack::new(world::GRASS, 1 + k * 20), 40);
            }
            if !mode.starts_with("shaderpack:") {
                self.fx.world.destroy_particles(glam::IVec3::new(p.x.floor() as i32 + 2, p.y.floor() as i32, p.z.floor() as i32 + 3), world::STONE);
            }
            match mode.as_str() {
                // AppleSkin：appleskin:hud、appleskin:tooltip（开物品栏，鼠标停在快捷栏第 2 格的面包上）
                m if m.starts_with("appleskin:") => {
                    modclient::ui_test_appleskin(&mut self.camera.game.player, &mut self.camera.game.inv, m);
                    if m == "appleskin:tooltip" {
                        self.open_inventory();
                        if let Some(g) = self.gui.as_mut() {
                            let (gw, gh) = g.size;
                            g.mouse = ((gw - 176.0) / 2.0 + 8.0 + 18.0 + 8.0, (gh - 166.0) / 2.0 + 142.0 + 8.0);
                        }
                    }
                }
                // 搬运：carry:block / carry:beast，后面加 3 是背后看、加 5 是正面看
                m if m.starts_with("carry:") => {
                    let c = &mut self.camera;
                    (c.game.inv.items[1], c.game.inv.offhand) = (None, None);
                    c.game.inv.carry = Some(Box::new(if m.contains("beast") {
                        let id = c.game.mobs.spawn(sim::mob::Kind::Sheep, c.game.player.pos + glam::DVec3::X * 3.0, false, false);
                        let i = c.game.mobs.find(id).unwrap();
                        sim::haul::Load::Beast(Box::new(c.game.mobs.lift(i)))
                    } else {
                        sim::haul::Load::Block { id: world::id_of("chest").unwrap(), inside: None, hive: None }
                    }));
                    for _ in 0..[('3', 1), ('5', 2)].iter().find(|x| m.ends_with(x.0)).map_or(0, |x| x.1) {
                        c.cycle_camera();
                    }
                }
                // 轻松建造：eff:wheel / eff:world（预览）/ eff:build（接着点第二下，真放）/ eff:<界面>（settings、builder、presets、pattern、add、mirror、random、picker、clip、history）
                m if m.starts_with("eff:") => {
                    let what = &m[4..];
                    let c = &mut self.camera;
                    c.game.player.set_mode(GameMode::Creative);
                    c.eff.set_mode(effortless::shape::Mode::Floor);
                    c.eff.pattern = effortless::pattern::Pattern {
                        enabled: true,
                        transformers: vec![effortless::pattern::Transformer::Mirror { name: String::new(), position: [c.game.player.pos.x.floor() + 0.5, c.game.player.pos.y.floor(), c.game.player.pos.z.floor() + 0.5], axis: effortless::pattern::Axis::X, size: 16 }, effortless::pattern::Transformer::Array { name: String::new(), offset: [0, 2, 0], count: 2 }],
                    };
                    if what == "world" || what == "build" {
                        c.game.player.x_rot = 40.0;
                        c.act(Act::Use, true);
                        c.act(Act::Use, false);
                        self.eff_test = Some(c.game.ticks);
                    } else if what == "wheel" {
                        let view = self.eff_view();
                        self.open_page(guns::ui::Page::Wheel(Box::new(effortless::wheel::Wheel::new(KeyCode::AltLeft, view))));
                    } else if let Some(g) = self.gui.as_ref() {
                        let e = &self.camera.eff;
                        let s = effortless::screens::Screen::test(g, what, &self.options.effortless, &e.pattern, self.camera.game.player.pos);
                        self.open_page(guns::ui::Page::Build(Box::new(s)));
                    }
                }
                // 背包：pack:<背包名>[:<升级卡名>…][:set<页>]，装些东西打开；有卡就点开第一张卡的页；
                // set<页> = 进存储设置界面并打开第几页（1 主设置 2 物品展示 3 不整理 4 记忆），顺便标几格
                m if m.starts_with("pack:") => {
                    let all: Vec<&str> = m[5..].split(':').collect();
                    let set = all.iter().find_map(|p| p.strip_prefix("set")).and_then(|v| v.parse::<usize>().ok());
                    let parts: Vec<&str> = all.into_iter().filter(|p| !p.starts_with("set")).collect();
                    let c = &mut self.camera;
                    if let Some(mut s) = Stack::named(parts[0], 1)
                        && let Some(i) = c.game.lv.pack_of(&mut s)
                    {
                        let mut cards = Vec::new();
                        for n in &parts[1..] {
                            if let Some(mut u) = Stack::named(n, 1) {
                                c.game.lv.upgrade_of(&mut u);
                                cards.push(u);
                            }
                        }
                        let p = &mut c.game.lv.backpacks[i];
                        for (k, u) in cards.into_iter().enumerate().take(p.upgrades.len()) {
                            p.upgrades[k] = Some(u);
                        }
                        p.tab = (parts.len() > 1) as u8;
                        for (k, (n, cnt)) in [("cobblestone", 64), ("iron_ingot", 30), ("oak_log", 12), ("bread", 5), ("torch", 64), ("diamond", 3)].into_iter().enumerate() {
                            if let Some(st) = Stack::named(n, 1) {
                                p.items[k * 2] = Some((st, cnt));
                            }
                        }
                        if set.is_some() {
                            p.no_sort = vec![0, 1];
                            p.memory = vec![(4, Stack::named("oak_log", 1).unwrap()), (7, Stack::named("apple", 1).unwrap())];
                            p.display = vec![2];
                            p.display_rot = 1;
                        }
                        c.game.inv.items[2] = Some(s);
                        c.game.lv.refresh_look(i);
                        self.open_backpack(backpack::Where::Main(2));
                        if let (Some(t), Some(g)) = (set, self.gui.as_mut())
                            && let Some(guns::ui::Page::Pack(scr)) = g.page.as_mut()
                        {
                            scr.test_settings(&self.camera.game.lv, t);
                        }
                    }
                }
                // 地上的背包：五档摆一排（钻石的装两个储罐、染成红黄）
                m if m == "packs" || m == "packs:near" => {
                    let near = m == "packs:near";
                    let c = &mut self.camera;
                    c.game.player.y_rot = 0.0;
                    c.game.player.x_rot = 30.0;
                    let at = c.game.player.pos.floor().as_ivec3() + glam::IVec3::new(-2, 0, 3);
                    for (k, (n, ..)) in world::backpack::TIERS.iter().enumerate() {
                        let Some(mut s) = Stack::named(n, 1) else { continue };
                        // 正面展示：皮革草方块、铜剑转 45°、铁苹果往外挪、金空格记住的火把
                        let shown = [("grass_block", 0, 0), ("diamond_sword", 1, 0), ("apple", 0, 8), ("torch", 0, 0)];
                        if let Some(&(what, rot, z)) = shown.get(k)
                            && let Some(i) = c.game.lv.pack_of(&mut s)
                            && let Some(w) = Stack::named(what, 1)
                        {
                            let p = &mut c.game.lv.backpacks[i];
                            if k == 3 {
                                p.memory.push((0, w));
                            } else {
                                p.items[0] = Some((w, 1));
                            }
                            p.display = vec![0];
                            (p.display_rot, p.display_z) = (rot, z);
                            c.game.lv.refresh_look(i);
                        }
                        if k == 4 {
                            s.tag = sim::backpack::with_colors(s.tag, [0xB02E26, 0xFED83D]);
                            if let Some(i) = c.game.lv.pack_of(&mut s) {
                                for slot in 0..2 {
                                    if let Some(mut t) = Stack::named("tank_upgrade", 1) {
                                        let u = c.game.lv.upgrade_of(&mut t).unwrap();
                                        c.game.lv.upgrades[u].text = if slot == 0 { "water" } else { "lava" }.into();
                                        c.game.lv.upgrades[u].set_num(sim::backpack::num::TANK, 3000);
                                        c.game.lv.backpacks[i].upgrades[slot] = Some(t);
                                    }
                                }
                                c.game.lv.refresh_look(i);
                            }
                        }
                        let id = world::reg().with(world::reg().default_of(n).unwrap(), "facing", "north");
                        let q = at + glam::IVec3::X * k as i32;
                        interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut c.game.lv, |e| {
                            e.set(q, id);
                            e.unpack(q, s);
                        });
                    }
                    // 凑近看皮革和铜的两个（正面展示的东西）
                    if near {
                        let c = &mut self.camera;
                        c.game.player.pos = (at.as_dvec3() + glam::DVec3::new(1.0, 0.0, -0.6)).with_y(c.game.player.pos.y - 0.6);
                        c.game.player.old_pos = c.game.player.pos;
                        c.game.player.x_rot = 25.0;
                    }
                }
                // 指令：chat:<一串用 ; 隔开的指令>，最后一条留在输入框里
                m if m.starts_with("chat:") => {
                    let lines: Vec<String> = m[5..].split(';').map(String::from).collect();
                    if let Some((last, done)) = lines.split_last() {
                        done.iter().for_each(|l| self.say_line(l));
                        if let Some(g) = self.gui.as_mut().filter(|_| !last.is_empty()) {
                            let c = &self.camera;
                            g.chat.start(last, &|b| commands::hints(b, c));
                        }
                    }
                }
                // 光影对比用的小场景：几根柱子、一间有门洞的石屋、一堵墙。
                "scene" => {
                    // 场景固定建在 (0, 64, 0)，相机位置用 --start 随便放。
                    let (bx, by, bz) = (0, 64, 0);
                    let mut put = |x: i32, y: i32, z: i32, id| {
                        self.streamer.set_block(bx + x, by + y, bz + z, id);
                    };
                    for (x, z, h) in [(-6, 8, 5), (-3, 12, 8), (1, 16, 3), (-9, 14, 12)] {
                        for y in -3..h {
                            put(x, y, z, world::STONE);
                        }
                    }
                    for x in 4..11 {
                        for z in 8..15 {
                            put(x, -1, z, world::SAND);
                            put(x, 4, z, world::STONE);
                            for y in 0..4 {
                                let wall = x == 4 || x == 10 || z == 8 || z == 14;
                                let door = (z == 8 && (x == 6 || x == 7) && y < 3) || (x == 4 && z == 11 && y == 1);
                                put(x, y, z, if wall && !door { world::STONE } else { world::AIR });
                            }
                        }
                    }
                }
                // 会动的东西：水、岩浆、床、告示牌、箱子、营火、架子、活塞、沙子、TNT。
                "live" => self.live_scene(),
                // 方块粒子和会动的盖子（relight 之后一直开着）。
                "lids" => self.lids_scene(),
                // 下雨、打雷（每两秒劈一下避雷针）。
                "rain" | "thunder" => {
                    self.lids_scene();
                    let w = &mut self.camera.game.lv.weather; // 摆场景，改权威的那一份
                    w.set(if mode == "rain" { 1 } else { 2 }, 1_000_000);
                    (w.rain, w.thunder, w.wet) = (1.0, w.thundering as u8 as f32, 1.0);
                }
                // 血条这些：受过伤、饿着、有效果、泡在水里；burn 着火；dead 死了；respawn 死了再重生；eat 正在吃。后面加 3 是第三人称。
                "hurt" | "burn" | "burn3" | "dead" | "dead3" | "respawn" | "eat" => {
                    let c = &mut self.camera;
                    c.game.player.set_mode(GameMode::Survival);
                    let v = &mut c.game.player.vitals;
                    (v.health, v.food, v.saturation, v.air) = (7.0, 9, 0.0, 130);
                    if mode.ends_with('3') {
                        c.camera_type = camera::CameraType::ThirdBack;
                    }
                    match mode.trim_end_matches('3') {
                        "burn" => v.fire = 4000,
                        "dead" | "respawn" => {
                            c.game.player.hurt(sim::vitals::Cause::Cactus, 50.0);
                        }
                        "eat" => {
                            c.game.inv.items[1] = Stack::named("bread", 60);
                            c.interact.use_down = true;
                            c.interact.press_use();
                        }
                        _ => {
                            c.game.player.consume("golden_apple", &sim::vitals::food("golden_apple").unwrap());
                            c.game.player.consume("rotten_flesh", &sim::vitals::Food { effects: &[(sim::vitals::Effect::Hunger, 600, 0, 1.0)], ..sim::vitals::food("rotten_flesh").unwrap() });
                        }
                    }
                }
                // 晚上躺在床上。
                "sleep" => {
                    self.live_scene();
                    self.camera.game.lv.day = 15000.0;
                    for z in 3..6 {
                        self.camera.lie_down(glam::IVec3::new(-4, 64, z), &WorldView(&self.streamer));
                        if self.camera.game.sleep.is_some() {
                            break;
                        }
                    }
                }
                // 打开某种方块的界面（box:furnace）；book:furnace 连配方书一起开，点一条做不了的、摊开一组。
                m if m.starts_with("box:") || m.starts_with("book:") => {
                    let at = glam::IVec3::new(1, 64, 2);
                    let id = world::blocks::reg().default_of(m.split_once(':').unwrap().1).unwrap_or(world::STONE);
                    self.streamer.set_block(at.x, at.y, at.z, id);
                    let lv = &mut self.camera.game.lv;
                    lv.adopt(at, id);
                    use sim::level::Kind;
                    use sim::uses::Menu as M;
                    let k = sim::level::kind(id);
                    if let Some(be) = lv.entities.get_mut(&at) {
                        for (i, n) in ["raw_iron", "coal", "iron_ingot", "oak_planks"].iter().enumerate() {
                            if let Some(s) = be.items.get_mut(i) {
                                *s = Stack::named(n, 10);
                            }
                        }
                        if k == Kind::Furnace {
                            (be.data, be.items[2]) = ([900, 1600, 120, 200], None);
                        }
                    }
                    let craft = &mut self.camera.game.inv.craft;
                    let menu = match k {
                        Kind::CraftingTable => {
                            [0, 1, 2].iter().for_each(|&i: &usize| craft[i] = Stack::named("iron_ingot", 3));
                            [4, 7].iter().for_each(|&i: &usize| craft[i] = Stack::named("stick", 3));
                            M::Craft(at)
                        }
                        Kind::Stonecutter => {
                            craft[0] = Stack::named("stone", 5);
                            M::Cutter(at)
                        }
                        Kind::Anvil => {
                            craft[0] = Stack::named("iron_pickaxe", 1).map(|s| Stack { damage: 200, ..s });
                            craft[1] = Stack::named("iron_ingot", 3);
                            M::Anvil(at)
                        }
                        Kind::Furnace => M::Furnace(at),
                        Kind::Hopper => M::Hopper(at),
                        Kind::Dispenser | Kind::Dropper => M::Dispenser(at),
                        Kind::Crafter => M::Crafter(at),
                        Kind::EnderChest => M::Ender(at),
                        Kind::Sign => M::Sign(at, false),
                        _ => M::Chest(at, None),
                    };
                    self.camera.game.player.pos = glam::DVec3::new(0.5, 64.0, 0.5);
                    if m.starts_with("book:") {
                        self.options.recipe_book = [[true, false]; 4];
                        self.camera.game.inv.craft = [None; 9];
                        self.camera.game.inv.items[9] = Stack::named("oak_planks", 12);
                        self.camera.game.inv.items[10] = Stack::named("stick", 12);
                    }
                    self.open_block(menu);
                    if m.starts_with("book:")
                        && let Some(g) = self.gui.as_mut()
                        && let Some(mut sc) = g.screen.take()
                    {
                        let (x, y) = (((g.size.0 - 147.0) / 2.0).floor() - 86.0, ((g.size.1 - 166.0) / 2.0).floor());
                        let mut w = WorldEdit(&mut self.streamer, &self.lod);
                        let mut port = Port::new(&mut self.camera.game, &mut w);
                        sc.update(g, &mut port);
                        sc.mouse_down(g, &mut port, x + 20.0, y + 40.0, 0, false);
                        sc.mouse_down(g, &mut port, x + 95.0, y + 65.0, 1, false);
                        g.mouse = (x + 45.0, y + 40.0);
                        g.screen = Some(sc);
                    }
                }
                // 多态合成（截图检查用，要带 --mods polymorph）：配方表里没有一种摆法合出两样的，直接填三样，点开选项。
                "polymorph" => {
                    self.camera.game.player.set_mode(GameMode::Survival);
                    self.open_inventory();
                    let game = &mut self.camera.game;
                    game.menu.outs = ["stone", "dirt", "oak_planks"].iter().filter_map(|n| Stack::named(n, 4)).collect();
                    game.menu.grid_was = Some(game.inv.craft[..4].to_vec());
                    if let Some(g) = self.gui.as_mut()
                        && let Some(mut sc) = g.screen.take()
                    {
                        let mut w = WorldEdit(&mut self.streamer, &self.lod);
                        let mut port = Port::new(&mut self.camera.game, &mut w);
                        sc.c.clone_from(&port.game().menu);
                        let hooks = port.game().lv.hooks.clone();
                        if let Some(c) = sc.crafting_results() {
                            let (x, y) = (c.x as f32, c.y as f32);
                            gui::modscreen::dispatch(modapi::client::ClientContent::of(&hooks), &mut sc, g, &mut port, x + 8.0, y - 14.0, false, gui::modscreen::MouseIn::Down(0));
                            g.mod_mouse_held = None;
                            g.mouse = (x + 30.0, y - 36.0);
                        }
                        g.screen = Some(sc);
                    }
                }
                // JEI（截图检查用）：jei=搜索词、jei:out:物品（怎么做）、jei:in:物品（能做什么）；:craft 结尾 = 在工作台里。
                m if m.starts_with("jei") => {
                    self.camera.game.player.set_mode(GameMode::Survival);
                    self.camera.game.inv.items[9] = Stack::named("oak_planks", 12);
                    self.camera.game.inv.items[10] = Stack::named("stick", 12);
                    self.options.jei = gui::jei::Config { history: true, list: vec!["torch".into()], ..Default::default() };
                    let (m, table) = m.strip_suffix(":craft").map_or((m, false), |m| (m, true));
                    if table {
                        let at = glam::IVec3::new(0, 64, 3);
                        self.streamer.set_blocks(&[(at.to_array(), world::blocks::reg().default_of("crafting_table").unwrap())]);
                        self.camera.game.player.pos = glam::DVec3::new(0.5, 64.0, 0.5);
                        self.open_block(sim::uses::Menu::Craft(at));
                    } else {
                        self.open_inventory();
                    }
                    if let Some(g) = self.gui.as_mut() {
                        let mut j = gui::jei::Jei::new(self.options.jei.clone());
                        j.test(&m[3..]);
                        g.jei = Some(j);
                        g.mouse = (g.size.0 / 2.0 + 20.0, g.size.1 / 2.0 + 10.0);
                    }
                }
                // 所有动物排成几排（都按住不动）：一种一只，再来小的、坐着的、扇翅膀的。
                m if m.starts_with("mobs") => {
                    use sim::mob::{flag, kind::ALL};
                    let c = &mut self.camera;
                    c.game.mobs = sim::mob::Mobs::new(5);
                    c.game.mobs.set_hooks(hooks::shared());
                    c.game.mobs.freeze = true;
                    for (i, k) in ALL.into_iter().enumerate() {
                        for row in 0..4 {
                            let at = glam::DVec3::new(i as f64 * 2.6 - 23.0, 64.0, 6.0 + row as f64 * 4.0);
                            let id = c.game.mobs.spawn(k, at, row == 1, false);
                            let n = c.game.mobs.find(id).unwrap();
                            let m = &mut c.game.mobs.list[n];
                            m.on_ground = true;
                            (m.yaw, m.yaw_o, m.head, m.head_o) = (150.0, 150.0, 150.0, 150.0);
                            match row {
                                0 | 1 => m.peck = 200,
                                2 => {
                                    m.set(flag::TAME | flag::SIT | flag::SLEEP | flag::SHEARED, true);
                                    m.peck = 30;
                                }
                                _ => {
                                    (m.eat, m.stand, m.stand_o, m.target) = (20, 1.0, 1.0, 999);
                                    (m.flap, m.flap_o, m.spread, m.spread_o, m.stride, m.stride_o, m.walk) = (1.0, 1.0, 1.0, 1.0, 0.8, 0.8, 3.0);
                                    m.peck = 200;
                                }
                            }
                        }
                    }
                }
                // 农夫琐事那些方块、动物各摆一份；farm:cage 打开鸡笼，farm:hive 对着蜂箱，farm:tip 冒提示。
                m if m.starts_with("home") => self.home_scene(m.split_once(':').map_or("", |x| x.1)),
                // 饰品栏：curio:gui、creative、hud、back（背枪挂枪）、wings、side。
                m if m.starts_with("curio") => self.curio_scene(m.split_once(':').map_or("", |x| x.1)),
                m if m.starts_with("farm") => self.farm_scene(m.split_once(':').map_or("", |x| x.1)),
                // 脚前挖一个很深的坑，停在地面下 N 格看坑壁上的矿（ores:N，要配 --earth）。
                m if m.starts_with("ores:") => {
                    let deep: f64 = m[5..].parse().unwrap_or(40.0);
                    let c: glam::IVec3 = p.floor().as_ivec3();
                    let list: Vec<_> = ((c.y - 135).max(1)..c.y + 12).flat_map(|y| (-20..20).flat_map(move |x| (2..40).map(move |z| ([c.x + x, y, c.z + z], world::AIR)))).collect();
                    let t = Instant::now();
                    self.streamer.set_blocks(&list);
                    println!("挖 {} 格 {:?}", list.len(), t.elapsed());
                    let pl = &mut self.camera.game.player;
                    pl.set_mode(GameMode::Creative);
                    pl.pos += glam::DVec3::new(0.0, -deep, 8.0);
                    (pl.old_pos, pl.flying) = (pl.pos, true);
                }
                // 走到最近的天然蜂巢跟前（截图检查用，要配 --earth）。
                "nest" => {
                    let c: glam::IVec3 = p.floor().as_ivec3() >> 4;
                    let mut all: Vec<_> = (-12..=12).flat_map(|x| (-12..=12).map(move |z| (x, z))).flat_map(|(x, z)| self.streamer.nests(c.x + x, c.z + z)).collect();
                    all.sort_by_key(|q| (q.as_dvec3().distance(p) * 8.0) as i64);
                    for q in all.iter().take(5) {
                        println!("蜂巢 {q} {}", self.streamer.block(q.x, q.y, q.z).map_or("没加载", |id| world::blocks::reg().block(id).name));
                    }
                    println!("附近 625 个区块里有 {} 个蜂巢，{} 只蜜蜂在巢里", all.len(), self.camera.game.mobs.hives.values().map(|h| h.bees.len()).sum::<usize>());
                    if let Some(q) = all.first() {
                        let pl = &mut self.camera.game.player;
                        pl.pos = q.as_dvec3() + glam::DVec3::new(0.5, -1.2, 3.5);
                        (pl.old_pos, pl.y_rot, pl.x_rot, pl.flying) = (pl.pos, 180.0, 0.0, true);
                    }
                }
                "people" => people_view::scene(&mut self.camera),
                "cracks" => cracks_view::scene(self),
                m if m.starts_with("things") => self.things_scene(m[6..].trim_start_matches(':')),
                // 三个材质包：面前一片花草（Wild Vanilla），手里铁锭、地上一排矿物（Fresh Ores）；texpacks:back 第三人称
                // 食物模组：food:<页签 0..7>[:<从第几个起>]，把那页能放的方块按默认状态摆 18 个（6 列）
                m if m.starts_with("fooddeco") => self.food_deco_scene(m.split(':').nth(1).unwrap_or("")),
                m if m.starts_with("foodbc") => self.food_bc_scene(m.split_once(':').map_or("", |v| v.1)),
                // 科技模组：一排方块 + 按零件表拼好的多方块（破碎机、焦炉、柴油发电机）；tech:<x,y,z,yaw,pitch>
                m if m.starts_with("tech") => self.tech_scene(m.split_once(':').map_or("", |v| v.1)),
                m if m.starts_with("foodkt") => self.food_kt_scene(m.split_once(':').map_or("", |v| v.1)),
                m if m.starts_with("foodkg") => self.food_kg_scene(m.rsplit(':').next().unwrap_or("")),
                m if m.starts_with("foodkc") => self.food_kc_scene(m.rsplit(':').next().unwrap_or("")),
                m if m.starts_with("foodbe") => self.food_be_scene(m.ends_with(":low")),
                m if m.starts_with("food:") => self.food_scene(&m[5..]),
                m if m.starts_with("texpacks") => self.packs_scene(m.split_once(':').map_or("", |x| x.1)),
                // 第三人称骑着驯鹿往前走，旁边一群会动的。
                "ride" => {
                    let c = &mut self.camera;
                    c.game.player.set_mode(GameMode::Survival);
                    c.game.player.flying = false;
                    let at = c.game.player.pos;
                    let id = c.game.mobs.spawn(sim::mob::Kind::Reindeer, at, false, false);
                    for k in sim::mob::kind::ALL {
                        c.game.mobs.spawn(k, at + glam::DVec3::new(k.index() as f64 - 9.0, 0.0, 12.0), false, false);
                    }
                    c.game.ride = Some(id);
                    c.camera_type = camera::CameraType::ThirdBack;
                    c.act(Act::Forward, true);
                }
                // 窗户模组的一排窗户（mod-registry 13.1，配 tools/模组接口/窗户截图检查.py）。
                "windows" => self.windows_scene(),
                // 窗户试玩（mod-registry 13.5）：windows-play:<place|use|dig>
                m if m.starts_with("windows-play:") => self.windows_play_start(&m["windows-play:".len()..]),
                // 模组生物（mod-entities 10.3，见 entities_view.rs）：entities:show、entities-play:<tab|egg|tempt|hit>
                "entities:show" => self.entities_show(),
                m if m.starts_with("entities-play:") => self.entities_play_start(&m["entities-play:".len()..]),
                // 吃东西试玩（mod-item-blockentity 3.4）
                "item-be-play:eat" => self.eat_play_start(),
                // 效果和粒子（mod-effects-particles 5.3）：effects:show、effects-play:<cookie|cake|steak|bowl>
                "effects:show" => self.effects_play_start("show"),
                m if m.starts_with("effects-play:") => self.effects_play_start(&m["effects-play:".len()..]),
                // 柜台试玩（mod-item-blockentity 5.4）：item-be-play:<open|dig>
                m if m.starts_with("item-be-play:") => self.be_play_start(&m["item-be-play:".len()..]),
                // 模组流体（mod-fluids 4.3，见 fluid_play.rs）
                "fluids:show" => self.fluids_show(),
                m if m.starts_with("fluids-play:") => self.fluid_play_start(&m["fluids-play:".len()..]),
                // 漏斗和模组菜单试玩（mod-menus 6.1）：mod-menus-play:<hopper|menu>
                m if m.starts_with("mod-menus-play:") => self.be_play_start(&m["mod-menus-play:".len()..]),
                // 物品使用试玩（mod-item-actions 7.1）：item-actions-play:<hammer|tooltip>
                m if m.starts_with("item-actions-play:") => self.action_play_start(&m["item-actions-play:".len()..]),
                // 会打人的生物试玩（mod-entity-ai 5.4）：ai-play:<chase|guard>
                m if m.starts_with("ai-play:") => self.ai_play_start(&m["ai-play:".len()..]),
                // 原版地形（vanilla-terrain 4.4，见 terrain_view.rs）：进世界时已经站好
                m if m.starts_with("terrain:") => self.camera.game.drops.list.clear(), // 只看地形，不要上面撒的掉落物
                // 拼图式结构（terrain-structures 7.1，见 structure_view.rs）：进世界时已经站好
                m if m.starts_with("structure:") || m.starts_with("packs:") || m == "commands:terrain" || m == "roofs" => self.camera.game.drops.list.clear(),
                "terrain-play:vanilla" => self.terrain_play_start(),
                m if m.starts_with("shaderpack:") => self.shader_view_scene(),
                // 地物试玩（mod-worldgen 6.1）：worldgen:<ore|pillar>
                m if m.starts_with("worldgen:") => self.worldgen_play_start(&m["worldgen:".len()..]),
                // 交互试玩（mod-interaction-events 10.6）：interaction-play:<carry|hit|toss>
                m if m.starts_with("interaction-play:") => self.interaction_play_start(&m["interaction-play:".len()..]),
                // 界面试玩、演示（mod-client-events D9）：试玩在 ui_play.rs 里每帧走，这里只装演示模组
                "ui-demo" => self.ui_demo_start(),
                m if m.starts_with("ui-play:") => {}
                // 五处照原版对齐的试玩（vanilla-parity-2）：在 parity_play.rs 里每帧走
                m if m.starts_with("parity:") => {}
                // 账号试玩（account-client）：在 account_play.rs 里每帧走
                m if m.starts_with("account:") => {}
                // 多人界面试玩（multiplayer-screens）：在 multiplayer_play.rs 里每帧走
                m if m.starts_with("multiplayer:") => {}
                // 联机总验收（net-acceptance）：在 accept_play.rs 里每帧走
                m if m.starts_with("accept:") => self.camera.game.drops.list.clear(),
                // 兼容桥（compat-bridge）：bridge:show、bridge-play:<trapdoor|path|eat>
                "bridge:show" => self.bridge_show(),
                m if m.starts_with("bridge-play:") => self.bridge_play_start(&m["bridge-play:".len()..]),
                // 指令试玩（mod-config-commands 8.2）：config-commands:<hint|place|clear>
                m if m.starts_with("config-commands:") => self.interaction_play_start(&m["config-commands:".len()..]),
                // 原版命令（vanilla-commands 5.1）：装上仓库里的测试数据包 testdata/datapacks/rmc_demo，跑完截图
                "commands:show" => self.commands_show(),
                // 同一个数据包，截图前附在猪身上看（commands-entity-actions 4.5）
                "commands:spectate" => self.commands_spectate(),
                // 命令试玩（commands-rules 第 7 组）：commands:<rules>
                m if m.starts_with("commands:") => self.command_play_start(&m["commands:".len()..]),
                // 全部方块各放一个（每种一格，隔一格），检查形状用。
                "blocks" => {
                    let r = world::blocks::reg();
                    let list: Vec<_> = r.blocks.iter().filter(|b| b.base != world::AIR).enumerate().map(|(i, b)| ([(i % 40) as i32 * 2, 64, (i / 40) as i32 * 2], b.base)).collect();
                    self.streamer.set_blocks(&list);
                }
                m if m == "survival" || m.starts_with("creative") => {
                    self.camera.game.player.set_mode(if mode == "survival" { GameMode::Survival } else { GameMode::Creative });
                    self.open_inventory();
                    if let Some(g) = self.gui.as_mut() {
                        if mode != "survival" && mode != "creative-inv" {
                            if let Some(sc) = g.screen.as_mut() {
                                let all = gui::screen::Tab::all();
                                sc.tab = all[mode.strip_prefix("creative").and_then(|k| k.parse().ok()).unwrap_or(2).min(all.len() - 1)];
                                if let gui::screen::Tab::Items(_) = sc.tab {
                                    sc.page = all.iter().position(|t| *t == sc.tab).unwrap_or(0) / 10;
                                }
                            }
                        }
                        if mode == "creative-inv"
                            && let Some(sc) = g.screen.as_mut()
                        {
                            sc.tab = gui::screen::Tab::Inventory;
                        }
                        // 鼠标停在快捷栏第 2 格（看提示框）
                        let (gw, gh) = g.size;
                        g.mouse = if mode == "survival" { ((gw - 176.0) / 2.0 + 8.0 + 18.0 + 8.0, (gh - 166.0) / 2.0 + 142.0 + 8.0) } else { ((gw - 195.0) / 2.0 + 9.0 + 18.0 + 8.0, (gh - 136.0) / 2.0 + 18.0 + 8.0) };
                    }
                }
                // 世界地图：map:纬度,经度,一格几个像素（或 map:x,z,像素,）；map:search、map:points、map:settings、map:new、map:pins。
                m if m.starts_with("map") => {
                    let here = self.camera.game.player.pos.floor().as_ivec3();
                    for (i, (n, icon, dx, dz)) in [("家", "home", 12, 8), ("矿洞入口", "mine", -60, 30), ("Farm", "", 40, -35), ("远山", "danger", -800, -1200)].into_iter().enumerate() {
                        self.map.points.list.push(map::waypoints::Point { name: n.into(), pos: [here.x + dx, here.y, here.z + dz], icon: icon.into(), color: map::waypoints::COLORS[i * 2], hidden: false });
                    }
                    self.map.points.died(self.camera.game.player.pos + glam::DVec3::new(-20.0, 0.0, -14.0), self.streamer.height().min_y());
                    let what = m.split_once(':').map_or("", |m| m.1);
                    if what == "live" {
                        self.live_scene();
                        self.camera.game.player.pos = glam::DVec3::new(0.5, 64.0, 0.5);
                        self.map.points.list.clear();
                    }
                    if what == "go" {
                        self.camera.game.teleport(-4_090_000.0, None, -220_000.0);
                    } else if what != "pins" {
                        self.open_map();
                        self.map.test(what);
                    }
                }
                // 真实第一人称：real[:look|feet|sneak|crawl|fly|map]，要带 --mods realcamera，开关和模式在 config/realcamera.json 里先写好。
                // 工程师手册：manual[:条目[,页]]
                m if m.starts_with("manual") => {
                    let mut man = Box::new(manual::Manual::new());
                    if let Some(a) = m.strip_prefix("manual:") {
                        let v: Vec<&str> = a.split(',').collect();
                        man.open_at(v[0], v.get(1).copied().unwrap_or("0"), v.get(2).copied().unwrap_or(""));
                    }
                    self.manual = Some(man);
                    self.open_manual();
                }
                m if m.starts_with("real") => {
                    let (_, what) = m.split_once(':').unwrap_or((m, ""));
                    let c = &mut self.camera;
                    c.game.inv.items[1] = Stack::named("iron_sword", 1);
                    c.game.player.set_mode(GameMode::Survival);
                    match what {
                        "look" => c.game.player.x_rot = 60.0,
                        "feet" => c.game.player.x_rot = 85.0,
                        "fly" => {
                            c.game.inv.armor[2] = Stack::named("elytra", 1);
                            c.game.player.pos.y += 150.0;
                            (c.game.player.old_pos, c.game.player.gliding, c.game.player.on_ground, c.game.player.elytra) = (c.game.player.pos, 1, false, true);
                        }
                        "sneak" => {
                            c.act(Act::Sneak, true);
                        }
                        "crawl" => {
                            c.act(Act::Crawl, true);
                        }
                        "map" => c.game.inv.items[1] = Stack::named("filled_map", 1),
                        _ => {}
                    }
                }
                _ => match mode.strip_prefix("in:").and_then(Page::parse) {
                    Some(p) => {
                        self.pause();
                        if let (Some(m), Some(g)) = (self.menu.as_mut(), self.gui.as_ref())
                            && p != Page::Pause
                        {
                            m.open(p, g, &self.options);
                        }
                    }
                    None => self.camera.game.player.set_mode(GameMode::Survival),
                },
            }
        }
        self.show_fps |= self.args.ui_test.as_deref() == Some("fps");
        // 轻松建造自测：点下第一格 10 刻以后转一下头，好看到一片预览
        if self.eff_test.is_some_and(|t| self.camera.game.ticks >= t + 10) {
            self.eff_test = None;
            self.camera.game.player.y_rot += 30.0;
            self.camera.game.player.x_rot = 55.0;
            if self.args.ui_test.as_deref() == Some("eff:build") {
                self.camera.act(Act::Use, true);
                self.camera.act(Act::Use, false);
            }
        }
        // 跑酷动作截图：parkour:<动作>:<第几刻>，从背后第三人称看，体力条一直在变（好让它显示）
        if let Some(m) = self.args.ui_test.as_deref().and_then(|m| m.strip_prefix("parkour:"))
            && self.load_done.is_some()
        {
            use sim::player::parkour::{Anim, Animator, Dir4};
            let (name, tick) = m.split_once(':').unwrap_or((m, "5"));
            let kind = match name {
                "dodge" => Anim::Dodge(Dir4::Left),
                "dodge_front" => Anim::Dodge(Dir4::Front),
                "kong" => Anim::KongVault { yrd: 0.0, yrd_o: 0.0 },
                "speed_vault" => Anim::SpeedVault { right: true },
                "wall_jump" => Anim::WallJump { right: false },
                "back_wall_jump" => Anim::BackwardWallJump,
                "vwall" => Anim::VerticalWallRun,
                "tap" => Anim::Tap,
                "charge" => Anim::ChargeJump,
                _ => Anim::JumpFromBar,
            };
            let c = &mut self.camera;
            if c.camera_type == camera::CameraType::FirstPerson && c.game.ticks > 2 {
                c.cycle_camera();
            }
            c.game.player.pk.anim = Some(Animator { kind, tick: tick.parse().unwrap_or(5) });
            c.game.player.pk.stamina.value = 1200 + (c.game.ticks % 2) as i32 * 40;
        }
        // 窗户试玩每刻走一步，做完自己截图
        self.windows_play();
        self.entities_play();
        self.eat_play();
        self.effects_play();
        self.be_play();
        self.fluid_play();
        self.action_play();
        self.ai_play();
        self.interaction_play();
        self.command_play();
        self.bridge_play();
        self.worldgen_play();
        self.terrain_play();
        self.commands_terrain_play();
        self.roofs_play();
        self.modes_play();
        // --ui-test 配 --out：第 60 刻自己截一张存到 --out 然后退出（显示器休眠时窗口截图是黑的）；窗户试玩、企鹅试玩、吃东西试玩、柜台试玩、交互试玩除外。
        // 加载拖过第 60 刻时，加载完就截（只截一次）
        if (self.args.ui_test.as_deref() == Some("shot")
            || self.args.ui_test.is_some() && self.args.out.is_some() && self.win_play.is_none() && self.ent_play.is_none() && self.eat_play.is_none() && self.effects_play.is_none() && self.be_play.is_none() && self.fluid_play.is_none() && self.action_play.is_none() && self.ai_play.is_none() && self.inter_play.is_none() && self.cmd_play.is_none() && self.ui_play.is_none() && self.parity_play.is_none() && self.account_play.is_none() && self.multiplayer_play.is_none() && self.bridge_play.is_none() && self.worldgen_play.is_none() && self.terrain_play.is_none() && self.beside_play.is_none())
            && self.load_done.is_some()
            && !self.shot_asked
            && self.modes_shot_ready()
            && self.camera.game.ticks >= if let Some(t) = shader_view::shot_after(self.args.ui_test.as_deref()).or(packs_view::shot_after(self.args.ui_test.as_deref())).or(self.commands_terrain_shot()).or(self.commands_shot()).or(self.roofs_shot()).or(guns_shot(self.args.ui_test.as_deref())) { t } else if self.args.out.is_some() { 60 } else { 40 }
        {
            self.shot_asked = true;
            self.renderer.as_mut().unwrap().want_shot();
        }
        if self.args.ui_test.as_deref() == Some("trees") && self.load_done.is_some() && matches!(self.camera.game.ticks, 100 | 180) && self.camera.game.ticks != self.walk_ticks {
            self.walk_ticks = self.camera.game.ticks;
            self.trees_scene(self.camera.game.ticks == 180);
        }
        if self.args.ui_test.as_deref() == Some("respawn")
            && let Some(g) = self.gui.as_mut()
            && g.death.as_ref().is_some_and(|d| d.ticks > 30)
        {
            g.death = None;
            self.camera.local.ask_respawn();
        }
        if self.args.ui_test.as_deref() == Some("thunder") && self.load_done.is_some() && self.camera.game.lv.bolts.is_empty() {
            self.camera.game.lv.strike(glam::IVec3::new(8, 64, 40));
        }
        if self.args.ui_test.as_deref() == Some("things:fire")
            && self.edit_test.0 == 1
            && self.camera.game.lv.rockets.len() < 3
            && let Some(s) = self.camera.game.inv.items[3]
        {
            let x = self.camera.game.ticks as f64 * 7.0 % 40.0 - 20.0;
            self.camera.game.lv.launch(glam::DVec3::new(x, 64.0, 34.0), None, &s, 0);
        }
        // 有界面开着时模组按键都算松开（照 Minecraft.setScreen 里的 KeyMapping.releaseAll，mod-client-ui D3）
        if self.ui.modal() || self.menu.is_some() || self.map.screen.is_some() || self.gui.as_ref().is_some_and(|g| g.screen.is_some() || g.sign.is_some() || g.page.is_some() || g.chat.open.is_some() || g.modes.is_some()) {
            modkeys::release_all(modapi::client::ClientContent::of(&self.camera.game.lv.hooks));
        }
        // 容器界面关着时没有拖动（界面开着时松开的键可能没送到，mod-client-ui D5）
        if let Some(g) = self.gui.as_mut().filter(|g| g.screen.is_none()) {
            g.mod_mouse_held = None;
        }
        if self.args.ui_test.as_deref() == Some("appleskin:hud") && self.load_done.is_some() {
            modclient::ui_test_appleskin_tick(&mut self.camera.game.inv, self.camera.game.ticks);
        }
        if self.args.ui_test.as_deref() == Some("hud") && self.load_done.is_some() && self.camera.game.ticks % 15 == 0 {
            let p = self.camera.game.player.pos;
            self.fx.world.destroy_particles(glam::IVec3::new(p.x.floor() as i32 + 1, p.y.floor() as i32 + 1, p.z.floor() as i32 + 3), world::STONE);
            self.camera.hands.swing.start();
        }
        // 自测：加载完以后每帧挖掉 / 放回脚下附近的一格，5 秒后打印帧时间并退出。
        if self.args.test_edit && let Some(f) = self.first_present {
            let t = (now - f).as_secs_f32();
            if self.load_done.is_some() {
                let n = self.edit_test.0;
                let p = self.camera.game.player.pos.floor().as_ivec3();
                let (dx, dz) = ((n % 9) as i32 - 4, ((n / 9) % 9) as i32 - 4);
                let y = p.y - 1 - ((n / 81) % 3) as i32;
                let id = if (n / 243) % 2 == 0 { world::AIR } else { world::STONE };
                let t0 = Instant::now();
                self.streamer.set_block(p.x + dx, y, p.z + dz, id);
                let ms = t0.elapsed().as_secs_f32() * 1000.0;
                self.edit_test.0 += 1;
                self.edit_test.1 = self.edit_test.1.max(ms);
                self.edit_test.2 = self.edit_test.2.max(dt * 1000.0);
                if self.edit_test.3.is_none() {
                    self.edit_test.3 = Some(now);
                }
                if let Some(t1) = self.edit_test.3
                    && (now - t1).as_secs_f32() > 5.0
                {
                    println!("改方块自测：{} 次，set_block 最长 {:.3} ms，期间最长一帧 {:.1} ms", self.edit_test.0, self.edit_test.1, self.edit_test.2);
                    el.exit();
                }
            } else if t > 60.0 {
                el.exit();
            }
        }
        self.fly_test(el, now, dt);
        if self.args.test_walk {
            let t = self.first_present.map(|f| (now - f).as_secs_f32()).unwrap_or(0.0);
            let walking = t > 2.0;
            self.camera.game.client.opts.auto_jump = true;
            self.camera.act(Act::Forward, walking);
            if walking && !self.camera.game.player.sprinting {
                self.camera.game.player.sprinting = true;
            }
            if walking && self.walk_start.is_none() {
                self.walk_start = Some((now, self.camera.game.player.pos));
                self.walk_ticks = self.camera.game.ticks;
            }
            if let Some((t0, p0)) = self.walk_start
                && (now - t0).as_secs_f32() >= 5.0
            {
                let d = (self.camera.game.player.pos - p0).with_y(0.0).length();
                println!(
                    "按住 W + Ctrl 5 秒：走了 {:.2} 格，{:.3} 格/秒；物理 tick {} 次（应 100），最长一帧 {:.1} ms，飞行 {}，潜行 {}，疾跑 {}",
                    d,
                    d / (now - t0).as_secs_f64(),
                    self.camera.game.ticks - self.walk_ticks,
                    self.walk_max_dt * 1000.0,
                    self.camera.game.player.flying,
                    self.camera.game.player.crouching,
                    self.camera.game.player.sprinting
                );
                el.exit();
            }
        }
        if self.load_done.is_some()
            && let Some(m) = self.args.ui_test.clone()
            && let Some(m) = m.strip_prefix("guns:")
        {
            self.guns_scene(m);
        }
        if self.camera.game.ticks >= 60
            && let Some(m) = self.home_open.take()
        {
            self.open_block(m);
        }
        // foodkg:rackkey：按下厨具架的键，鼠标指着第二格
        if self.camera.game.ticks == 40 && self.args.ui_test.as_deref() == Some("foodkg:rackkey") {
            self.do_act(Act::KgRack);
        }
        if self.camera.game.ticks >= 40
            && self.args.ui_test.as_deref() == Some("foodkg:rackkey")
            && let Some(g) = self.gui.as_mut()
        {
            let (w, h) = (g.size.0.floor(), g.size.1.floor());
            g.mouse = ((w / 2.0).floor() - 97.0 + 59.0 + 8.0, ((h / 2.0).floor() - 72.0).min(h - 198.0).max(0.0) + 29.0 + 8.0);
        }
        // home:computer0..3：开好机以后点开第几个程序
        if let Some(i) = self.args.ui_test.as_deref().and_then(|m| m.strip_prefix("home:computer")?.parse::<usize>().ok())
            && matches!(self.camera.game.ticks, 120..125 | 150..155)
            && let Some(g) = self.gui.as_mut()
            && let Some(mut p) = g.page.take()
        {
            let [x, y] = home::page::center(g, 256.0, 150.0);
            g.mouse = if self.camera.game.ticks < 130 { (x + 30.0 + i as f32 * 46.0, y + 30.0) } else { (x + 128.0, y + 78.0) };
            let mut out = Vec::new();
            if (i == 0) == (self.camera.game.ticks >= 130) || self.camera.game.ticks == 120 {
                p.input(g, &mut Port::new(&mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod)), guns::ui::In::Down(0, false), 0.0, &mut || None, &mut out);
            }
            g.page = Some(p);
        }
        let ticks_before = self.camera.game.ticks;
        self.camera.game.sim_radius = self.view.min(10);
        {
            let [rain, thunder] = self.camera.replica.level.weather.levels(self.camera.pt());
            let t = self.app_start.elapsed().as_secs_f32();
            self.fx.world.wind = [t, 1.0 + rain * 0.5 + thunder * 0.8];
        }
        let slept = self.camera.game.sleep.is_some();
        // 遗留：Carry On 的逻辑迁成模组以后删（mod-client-render D7）
        self.camera.interact.carry_key = modkeys::carry_key_down(&self.options, modapi::client::ClientContent::of(&self.camera.game.lv.hooks));
            self.admit();
            self.camera.frame(dt as f64, &mut WorldEdit(&mut self.streamer, &self.lod), &mut self.fx);
        // 这几刻里改的方块马上要读得到：放下告示牌当帧就打开它的界面
        self.deliver_chunks();
        for (p, hide) in self.fx.lids.changes.drain(..) {
            self.streamer.hide([p.x, p.y, p.z], hide);
        }
        // 躺下放开鼠标（要点“起床”），起来再收回去
        if self.camera.game.sleep.is_some() != slept {
            self.set_grab(slept);
            if slept {
                self.hold_pressed();
            } else {
                self.camera.release_all();
                self.center_mouse();
            }
        }
        self.eff_out();
        self.dialogs(self.gui.as_ref().is_some_and(|g| g.sidebar.0 != self.camera.game.ticks));
        if let Some(g) = self.gui.as_mut() {
            if self.camera.remote() {
                // 影子的表是空的，照收到的显示
                self.camera.replica.items.show();
            } else {
                let lv = &self.camera.game.lv.packs;
                let mut packs = gui::PACKS.write().unwrap();
                if packs.len() > lv.len() {
                    packs.clear();
                }
                let n = packs.len();
                packs.extend_from_slice(&lv[n..]);
                gui::show_looks(&self.camera.game.lv.pack_looks);
            }
            g.time = self.camera.game.lv.time;
            gui::NOW.store(g.time, std::sync::atomic::Ordering::Relaxed);
            self.camera.game.cmd.words = g.words();
        }
        self.chat_frame();
        if let Some(g) = self.gui.as_mut() {
            if g.sidebar.0 != self.camera.game.ticks {
                let game = &self.camera.game;
                g.sidebar = (game.ticks, self.camera.replica.hud.board.sidebar(&game.cmd.me.name));
                g.bars.set(self.camera.replica.hud.bars.iter());
                g.bars.points = game.cmd.engine.waypoints(&game.lv, &game.player, &game.mobs, game.ride);
            }
            g.toasts.add(std::mem::take(&mut self.camera.replica.hud.toasts));
            for s in g.toasts.update() {
                self.fx.sounds.play(options::SND_UI, s, None, 1.0, 1.0);
            }
        }
        if let (Some(k), Some(g)) = (self.camera.say.take(), self.gui.as_mut()) {
            let mut t = g.tr(k);
            for (k, a) in std::mem::take(&mut self.camera.say_args).into_iter().enumerate() {
                let v = match a {
                    sim::uses::Arg::Item(id) => g.item_name(id),
                    sim::uses::Arg::Num(n) => n.to_string(),
                    sim::uses::Arg::Tenths(n) => format!("{}.{}", n / 10, n % 10),
                    sim::uses::Arg::Key(k) => g.tr(k),
                    sim::uses::Arg::Text(ref s) => s.clone(),
                };
                let nth = format!("%{}$s", k + 1);
                if let Some(i) = t.find(&nth) {
                    t.replace_range(i..i + nth.len(), &v);
                } else if let Some(i) = t.find("%s").or_else(|| t.find("%d")) {
                    t.replace_range(i..i + 2, &v);
                } else {
                    // 没有占位的（森罗菜谱的“缺少：”）：物品 → “ 名字”，数 → “×数”
                    t += &match a {
                        sim::uses::Arg::Item(_) => format!(" {v}"),
                        sim::uses::Arg::Num(_) | sim::uses::Arg::Tenths(_) => format!("×{v}"),
                        sim::uses::Arg::Key(_) | sim::uses::Arg::Text(_) => format!(" {v}"),
                    };
                }
            }
            g.message = (t, 60);
        }
        if let (Some(t), Some(g)) = (self.camera.game.hands_on.note.take(), self.gui.as_mut()) {
            g.message = (t.named(&|k, a| commands::fill(g.tr(k), a)).render(&|k, a| commands::fill(g.tr(k), a)), 60);
        }
        if let Some(g) = self.gui.as_mut() {
            if let Some((k, args)) = self.camera.note.take() {
                g.note(k, &args);
            }
            self.camera.tips.drain(..).for_each(|k| g.tip(k));
        }
        if let Some(m) = self.camera.open.take() {
            self.open_block(m);
        }
        for s in self.camera.remote_menus() {
            self.remote_screen(s);
        }
        for m in std::mem::take(&mut self.camera.replica.inventory.pages) {
            self.open_block(m);
        }
        self.remote_outs();
        if let Some(w) = self.camera.pack.take() {
            self.open_backpack(w);
        }
        if let Some(w) = self.camera.toolbox.take() {
            self.open_toolbox(w);
        }
        if std::mem::take(&mut self.camera.manual) {
            self.open_manual();
        }
        // 联机时开哪台由服务端说
        let remote = self.camera.remote();
        if let Some(id) = self.camera.pocket.take().filter(|_| !remote) {
            self.open_block(sim::uses::Menu::Cc(::game::menu::HERE, id));
        }
        if let Some(off) = self.camera.projector.take()
            && let Some(s) = *self.camera.game.inv.hand(off)
        {
            self.open_page(guns::ui::Page::Projector(Box::new(projector::ProjectorPage::new(off, s))));
        }
        if let Some(tag) = self.camera.survey.take()
            && let Some(sim::tech::ItemData::Survey(d)) = sim::tech::item_data(tag)
            && let Some(p) = survey::SurveyPage::new(d)
        {
            self.open_page(guns::ui::Page::Survey(Box::new(p)));
        }
        // 权威一侧这几刻里开了随身界面、关了容器
        self.take_opened();
        if std::mem::take(&mut self.camera.close) && self.gui.as_ref().is_some_and(|g| g.screen.as_ref().is_some_and(|s| s.menu.is_some())) {
            self.close_screen();
        }
        self.check_screen();
        self.check_death();
        if let Some(g) = self.gui.as_mut() {
            for _ in ticks_before..self.camera.game.ticks {
                g.tick(self.camera.game.inv.selected_stack());
                g.bars.recent.tick(&self.camera.game.player);
                if let Some((volume, pitch)) = g.meters.tick(&self.camera.game.player) {
                    self.fx.sounds.play(options::SND_PLAYER, "ui.hud.bubble_pop", None, volume, pitch);
                }
            }
        }

            self.pump_world();
            self.ships.update(&mut self.streamer, self.camera.column(), &self.pools);
            self.pending.push(std::mem::take(&mut self.ships.removals), self.ships.meshes.drain(..).collect());
        if self.save.is_some() && self.load_done.is_some() && self.last_save.elapsed().as_secs() >= AUTOSAVE_SECS {
            self.save_world();
        }

        let base = self.lod.base;
        let mut lod_radii = [0f32; 8];
        for (l, r) in lod_radii.iter_mut().enumerate() {
            *r = world::lod::radius(base, l as u32);
        }
        let (cam_pos, camera) = self.camera.camera(&WorldView(&self.streamer));
        let mut entities = blockitem::Verts::default();
        let eye_light = {
            let (s, b) = self.streamer.light_at(cam_pos.x.floor() as i32, cam_pos.y.floor() as i32, cam_pos.z.floor() as i32);
            [s as f32 / 15.0, b as f32 / 15.0]
        };
        let first_person = self.camera.camera_type == camera::CameraType::FirstPerson;
        let body = self.camera.shows_body();
        let shown = !(self.hide_gui && first_person);
        let hands = if shown || body { self.camera.entity_vertices(cam_pos, &mut entities, eye_light, self.gui.as_mut(), &mut self.maps) } else { None };
        {
            let p = &self.camera.game.player;
            let pt = self.camera.pt();
            let pp = p.pos_at(pt as f64);
            let target = glam::DVec3::new(pp.x, pp.y + p.eye_height_target() as f64 / 2.0, pp.z);
            let q = glam::Quat::from_euler(glam::EulerRot::YXZ, std::f32::consts::PI - p.y_rot.to_radians(), -p.x_rot.to_radians(), 0.0);
            let st = &self.streamer;
            let eye = people::Eye { pos: cam_pos, turn: glam::Quat::from_mat4(&camera.view).conjugate(), yaw: p.y_rot + if self.camera.camera_type == camera::CameraType::ThirdFront { 180.0 } else { 0.0 }, pt };
            people::emit(&mut entities, &self.camera.replica, &self.camera.game, &self.looks, eye, |x, y, z| st.light_at(x, y, z));
            if let Some(g) = self.gui.as_mut().filter(|_| !self.hide_gui) {
                people::emit_names(&mut entities, &self.camera.replica, g, eye, |x, y, z| st.light_at(x, y, z));
            }
            self.fx.world.emit(self.camera.replica.entities.drops(), &mut entities, cam_pos, pt, q, target, |x, y, z| st.light_at(x, y, z));
            if let Some(g) = self.gui.as_mut() {
                let view = WorldView(st);
                live::emit(&mut entities, &self.camera.game.lv, &self.camera.replica.block_entities, &self.fx.lids, &self.fx.home, g, |p| sim::Blocks::block(&view, p.x, p.y, p.z), cam_pos, pt, self.camera.game.seat.map(|s| {
                    let pl = &self.camera.game.player;
                    (s.pos, pl.y_body_rot_o + (pl.y_body_rot - pl.y_body_rot_o) * pt)
                }), |x, y, z| st.light_at(x, y, z));
                modblockentity::emit(&mut entities, &self.camera.game.lv, self.camera.replica.block_entities.iter(), |p| sim::Blocks::block(&view, p.x, p.y, p.z), cam_pos, pt, |x, y, z| st.light_at(x, y, z));
                live::thrown(&mut entities, &self.camera.game.lv, cam_pos, pt, |x, y, z| st.light_at(x, y, z));
                // 命令的展示实体（commands-entity-data design.md D8）
                let unseen = self.camera.unseen();
                let things = self.camera.game.cmd.engine.things().iter().filter(|t| unseen != Some(sim::commands::EntityId::Thing(t.id)));
                let shown = display_entities::collect(things,(p.y_rot, p.x_rot), pt);
                display_entities::emit(&mut entities, &shown, g, cam_pos, |x, y, z| st.light_at(x, y, z));
                // 沉浸原油 ProjectorItem.ClientRenderHandler：快捷栏 / 副手上的投影仪
                {
                    let target = self.camera.interact.hit().map(|h| (h.pos, if h.normal.y > 0 { sim::place::UP } else { 0 }));
                    let get = |q: glam::IVec3| sim::Blocks::block(&view, q.x, q.y, q.z);
                    let t = p.tick_count as f32 + pt;
                    let r = &mut self.fx.world.rng;
                    let mut rng = || r.d() as f32;
                    projector::emit(&mut entities, &self.camera.game.inv, &get, target, p.y_rot, cam_pos, t, &mut rng);
                }
                // 沉浸原油 LubricatorGhostRenderer：手里拿着自动润滑器
                if [self.camera.game.inv.selected_stack(), self.camera.game.inv.offhand].iter().flatten().any(|s| s.name() == "auto_lubricator") {
                    iedyn::lube_ghosts(&mut entities, &self.camera.replica.block_entities, &|q: glam::IVec3| sim::Blocks::block(&view, q.x, q.y, q.z), cam_pos, pp.floor().as_ivec3());
                }
                let scene = things::Scene { cam: cam_pos, forward: camera.view.transpose().transform_vector3(glam::Vec3::NEG_Z), pt, lv: &self.camera.game.lv, entities: &self.camera.replica.entities, maps: &self.camera.replica.maps, player: p, first_person: first_person && !body,
                    turn: glam::Quat::from_mat4(&camera.view).conjugate(), aimed: self.camera.interact.mob(), held: [self.camera.game.inv.selected_stack(), self.camera.game.inv.offhand].map(|s| s.map(|s| s.name())), home: self.camera.game.home() };
            scene.emit(&mut entities, g, &mut self.maps, |x, y, z| st.light_at(x, y, z));
                if interact::wrench(&self.camera.game.inv) && !self.hide_gui {
                    let i = &self.camera.game.hands_on;
                    let eye = pp + glam::DVec3::Y * p.eye_height_target() as f64;
                    home::wires::emit(&mut entities, &self.camera.replica.block_entities, i.wire, i.linking, cam_pos, eye, p.look_vector().as_dvec3(), self.app_start.elapsed().as_secs_f64());
                }
            }
            iewire::emit(&mut entities, &self.camera.game.lv, &mut self.fx.iewire, cam_pos, |x, y, z| st.light_at(x, y, z));
            weather::emit(&mut entities, &self.camera.game.lv, &self.camera.replica.level.weather, st, cam_pos, pt);
            let light = |c: glam::IVec3| {
                let (s, b) = st.light_at(c.x, c.y, c.z);
                [s as f32 / 15.0, b as f32 / 15.0]
            };
            effortless::draw::world(&mut entities, &self.camera.eff, &self.camera.eff_cfg, cam_pos, self.camera.game.player.look_vector(), &light, self.gui.as_mut());
            // 听者 = 相机
            self.fx.sounds.set_listener(cam_pos.as_vec3(), q * glam::Vec3::X);
            self.fx.cc_audio.frame(&self.fx.sounds, &self.camera.game.lv, cam_pos, dt);
        }
        // 画面用的时刻；太阳、月亮方向在画之前算（光影模块可以让轨迹倾斜；阴影贴图要用）。
        let now_time = self.camera.replica.level.clock.view(self.camera.pt());
        let mut attrs = vanilla_attrs(now_time, (self.view * 16) as f32, self.lod_reach());
        {
            let w = &self.camera.replica.level.weather;
            let levels = w.levels(self.camera.pt());
            let c = self.streamer.climate(cam_pos.x.floor() as i32, cam_pos.z.floor() as i32);
            // 雨雾：头顶没遮住才有，慢慢变（AtmosphericFogEnvironment.updateRainFogState）
            let to = levels[0] * ((eye_light[0] * 15.0 - 8.0) / 7.0).clamp(0.0, 1.0) * if c.rain { 1.0 } else { 0.5 };
            self.rain_fog += (to - self.rain_fog) * (dt * 4.0).min(1.0);
            weather::tint(&mut attrs, levels, self.rain_fog);
            if w.flash > 0 {
                // 闪电照亮天空
                for (i, f) in [0.8, 0.8, 1.0].into_iter().enumerate() {
                    attrs[0][i] += (f - attrs[0][i]) * 0.22;
                }
                attrs[7][0] = 1.0;
            }
            (attrs[0][3], attrs[1][3]) = (levels[0], levels[1]);
            attrs[3][3] = if c.rain && !c.cold(cam_pos.y as i32) { w.wet } else { 0.0 };
            attrs[4][3] = (w.flash > 0) as u8 as f32;
        }
        // 失明（BlindnessFogEnvironment）：雾拉到 5 格，最后一秒慢慢散；雾和天变黑（getModifiedDarkness）
        if let Some(&(_, left, _)) = self.camera.game.player.vitals.effects.iter().find(|e| e.0 == sim::vitals::Effect::Blindness) {
            let d = attrs[9][1] + ((left as f32 / 20.0).min(1.0)) * (5.0 - attrs[9][1]);
            attrs[9] = [d * 0.25, d, d * 0.8, d * 0.8];
            let dark = if left <= 19 { left as f32 / 20.0 } else { 1.0 };
            for c in [0, 1] {
                (0..3).for_each(|i| attrs[c][i] *= 1.0 - dark);
            }
        }
        attrs[10][1] = self.options.gamma;
        attrs[10][3] = eye_light[0];
        // 渲染线程上一次写回的光影参数
        let back = self.renderer.as_ref().map(|r| r.view.clone()).unwrap_or_default();
        let tilt = back.sun_tilt.unwrap_or(0.0).to_radians();
        let lean = |d: [f32; 3]| [d[0], d[1] * tilt.cos() - d[2] * tilt.sin(), d[1] * tilt.sin() + d[2] * tilt.cos()];
        let (sun, moon) = if VANILLA_ENV.get().is_some() {
            (celestial_dir(attrs[8][0]), celestial_dir(attrs[8][1]))
        } else {
            let d = game::time::sun_dir(now_time);
            (d, [-d[0], -d[1], -d[2]])
        };
        let (sun, moon) = (lean(sun), lean(moon));
        let shadow = back.shadow_distance.map(|distance| {
            let l = if sun[1] > 0.0 { sun } else { moon };
            gfx::ShadowRequest { light: glam::Vec3::from(l).normalize_or(glam::Vec3::Y), distance }
        });
        let climate = self.tint.update(cam_pos.x, cam_pos.z);
        {
            let st = &self.streamer;
            let light = |p: glam::DVec3| {
                let (s, b) = st.light_at(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32);
                [s as f32 / 15.0, b as f32 / 15.0]
            };
            self.fells.emit(&mut entities, &self.camera.game.lv.timber, cam_pos, self.camera.pt(), &climate, light);
            self.fx.world.climate = climate.clone();
        }
        let mut shadow_entities = blockitem::Verts::default();
        let grip = if shadow.is_some() { self.camera.own_shadow(cam_pos, &mut shadow_entities) } else { None };
        // 时间抗锯齿：16 帧一轮的 Halton(2,3) 抖动，幅度不到一个像素。
        let jitter = match back.taa_blend {
            Some(b) if b > 0.0 => {
                self.jitter_index = self.jitter_index % 16 + 1;
                let halton = |mut i: u32, b: u32| {
                    let (mut f, mut r) = (1.0f32, 0.0f32);
                    while i > 0 {
                        f /= b as f32;
                        r += f * (i % b) as f32;
                        i /= b;
                    }
                    r - 0.5
                };
                let (w, h) = self.renderer.as_ref().map(|r| r.extent()).unwrap_or((16, 9));
                [halton(self.jitter_index, 2) * 2.0 / w.max(1) as f32, halton(self.jitter_index, 3) * 2.0 / h.max(1) as f32]
            }
            _ => [0.0; 2],
        };
        let aspect = self.renderer.as_ref().map_or(16.0 / 9.0, |r| r.extent().0 as f32 / r.extent().1.max(1) as f32);
        // 枪：手里的、别人看到的、地上的、飞着的
        let mut paint = guns::look::Paint::default();
        paint.f.uploads = guns::look::uploads();
        let hand_fov = if first_person { self.camera.guns.hand_fov().to_radians() } else { 70f32.to_radians() };
        {
            use guns::look::Layer;
            let cam = guns::view::Cam { pos: cam_pos, view: camera.view, clip: camera.view_proj(aspect), fov: camera.fov_y, hand_fov, aspect, pt: self.camera.pt(), light: eye_light };
            let g = &mut self.camera.guns;
            for s in entities.solids.drain(..).filter(|s| s.at.w_axis.truncate().length_squared() < 4096.0) {
                guns::view::solid(&mut paint, Layer::World, s.id, s.tag, &s.at, s.light);
                if shadow.is_some() {
                    guns::view::solid(&mut paint, Layer::Shadow, s.id, s.tag, &s.at, s.light);
                }
            }
            for s in shadow_entities.solids.drain(..) {
                guns::view::solid(&mut paint, Layer::Shadow, s.id, s.tag, &s.at, s.light);
            }
            // 身上的 WarBorn 护甲
            let white = [1.0, 1.0, 1.0, 0.0];
            for g in entities.geos.drain(..).filter(|g| g.mats.first().is_some_and(|m| m.w_axis.truncate().length_squared() < 4096.0)) {
                paint.piece(Layer::World, &g.look, g.look.texture, &glam::Mat4::IDENTITY, &g.mats, &g.show, g.light, white, false);
                if shadow.is_some() {
                    paint.piece(Layer::Shadow, &g.look, g.look.texture, &glam::Mat4::IDENTITY, &g.mats, &g.show, g.light, white, false);
                }
            }
            for g in shadow_entities.geos.drain(..) {
                paint.piece(Layer::Shadow, &g.look, g.look.texture, &glam::Mat4::IDENTITY, &g.mats, &g.show, g.light, white, false);
            }
            if first_person && shown {
                g.draw_first(&mut paint, &cam);
            }
            if let Some(h) = hands {
                g.draw_third(&mut paint, &cam, h, eye_light, shadow.is_some(), true);
            } else if let Some(h) = grip {
                g.draw_third(&mut paint, &cam, h, eye_light, true, false);
            }
            let st = &self.streamer;
            g.draw_world(&mut paint, &cam, shadow.is_some(), |p| {
                let (s, b) = st.light_at(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32);
                [s as f32 / 15.0, b as f32 / 15.0]
            });
            border::draw(&mut paint, &self.camera.game.lv.border, cam_pos, &cam.clip, cam.pt, (self.view * 16) as f64, START.elapsed().as_millis());
        }
        let mut glass = self.glass.collect(&camera, aspect);
        let (bodies, dry_uploads, point_lights) = self.ships.frame(cam_pos, &mut glass);
        let (glass_faces, glass_sections, glass_gen) = glass;
        let hit = self.camera.frame_hit(&WorldView(&self.streamer)).filter(|_| !self.hide_gui);
        let (view, pt, day) = (WorldView(&self.streamer), self.camera.pt(), now_time.rem_euclid(24000.0));
        let st = &self.streamer;
        mobs::shots(&mut entities, self.camera.replica.entities.shots(), cam_pos, glam::Quat::from_mat4(&camera.view).conjugate(), pt, |x, y, z| st.light_at(x, y, z));
        let night = (13000.0..23000.0).contains(&day);
        let hens = mobs::caged(&self.camera.replica.block_entities, |p| sim::Blocks::block(&view, p.x, p.y, p.z), cam_pos);
        let clock = (self.camera.game.ticks % 72_000) as f32 + pt;
        let held = std::mem::take(&mut entities.beasts);
        let unseen = self.camera.unseen();
        let herd = self.herd.as_mut().map(|h| { h.clock = clock; h }).map(|h| h.frame(self.camera.replica.entities.mobs().iter().filter(|m| unseen != Some(sim::commands::EntityId::Mob(m.id))).chain(&hens), &held, cam_pos, &camera, aspect, pt, night, shadow.is_some(), |x, y, z| st.light_at(x, y, z)));
        drop(view);
        // 沉浸工程画在世界里的提示（旋转台箭头、传送带象限、栈道叉）
        let ie_world = hit.map(|h| {
            let id = sim::Blocks::block(&WorldView(&self.streamer), h.pos.x, h.pos.y, h.pos.z);
            let face = world::blocks::DIR_VEC.iter().position(|v| glam::IVec3::from(*v) == h.normal).unwrap_or(2);
            ieoverlay::world(&self.camera.replica.block_entities, h.pos, id, face, h.point, self.camera.game.inv.selected_stack(), self.shift, self.camera.game.ticks, cam_pos)
        });
        let mut outline = hit.map_or(Vec::new(), |h| outline::lines(sim::Blocks::block(&WorldView(&self.streamer), h.pos.x, h.pos.y, h.pos.z), h.pos, cam_pos));
        if let Some(w) = ie_world {
            outline.extend(w.lines);
            entities.glass.extend(w.fill);
        }
        // 世界渲染阶段的事件（mod-client-events D8）
        let lines = stagelines::collect(modapi::client::event::ClientBus::of(&self.camera.game.lv.hooks), cam_pos, pt);
        let per_px = 2.0 * (camera.fov_y * 0.5).tan() / self.renderer.as_ref().map_or(1080, |r| r.extent().1).max(1) as f32;
        stagelines::emit(lines.lines(), cam_pos, per_px, &mut entities.solid, &mut entities.glass);
        let input = FrameInput {
            min_y: self.streamer.height().min_y(),
            mobs: herd.unwrap_or_default(),
            models: paint.f,
            entities: entities.solid,
            glass_entities: entities.glass,
            glass_faces,
            glass_sections,
            glass_gen,
            outline,
            wind: self.fx.world.wind,
            tread: {
                let p = &self.camera.game.player;
                if p.on_ground && p.mode != GameMode::Spectator {
                    self.tread.press(cam_pos, p.pos_at(pt as f64), 0.3);
                }
                for m in self.camera.replica.entities.mobs().iter().filter(|m| m.on_ground) {
                    self.tread.press(cam_pos, m.old.lerp(m.pos, pt as f64), m.width() as f32 / 2.0);
                }
                self.tread.update(dt)
            },
            climate,
            texture_updates: self.animate(),
            shadow,
            shadow_entities: {
                let mut v = shadow_entities;
                v.solid.append(&mut v.glass);
                v.solid
            },
            jitter,
            camera,
            cull_camera: self.frozen_cull,
            occlusion: self.occlusion,
            sky: SKY,
            lod_radii,
            lod_levels: self.far_levels(),
            cover: self.lod.cover(),
            gaps: self.lod.gaps(),
            hand_proj: {
                let (w, h) = self.renderer.as_ref().map(|r| r.extent()).unwrap_or((16, 9));
                glam::Mat4::perspective_infinite_reverse_rh(hand_fov, w as f32 / h.max(1) as f32, 0.05)
            },
            cracks: {
                let g = &self.camera.game;
                let list = self.camera.replica.cracks.list(g.hands_on.crack(), g.player.pos, gfx::terrain::MAX_CRACKS);
                list.into_iter().map(|(p, stage)| (p.to_array(), CRACK_LAYER + stage)).collect()
            },
            bodies,
            dry_uploads,
            point_lights,
        };
        let tick = now_time.floor() as i64;
        if tick != self.flicker.1 {
            let n = if self.flicker.1 == i64::MIN { 1 } else { (tick - self.flicker.1).clamp(0, 20) };
            for _ in 0..n {
                let mut rnd = || {
                    let st = &mut self.flicker.2;
                    *st ^= *st << 13;
                    *st ^= *st >> 7;
                    *st ^= *st << 17;
                    (*st >> 40) as f32 / (1u64 << 24) as f32
                };
                let (a, b, c, d) = (rnd(), rnd(), rnd(), rnd());
                self.flicker.0 += (a - b) * c * d * 0.1;
                self.flicker.0 *= 0.9;
            }
            self.flicker.1 = tick;
        }
        attrs[7][3] = 1.4 + self.flicker.0;
        // 系统叠加层：准星（第一人称、非旁观）。选中框走 FrameInput.outline。
        {
            // 位 1 准星、2 用亮度选项（原版光照模块自己会用，不重复）、4 起是界面尺寸
            let mut flags = self.gui.as_ref().map_or(1, |g| g.scale) << 4;
            if !back.vanilla_light {
                flags |= 4;
            }
            // 位 8..10 WarBorn 屏幕效果（夜视仪 / 望远镜；原版不分第几人称）
            flags |= crate::warborn::vision(&self.camera.game.inv, self.camera.game.hands_on.scoping.is_some()) << 8;
            let mut wide = None;
            if first_person && !self.hide_gui && self.camera.game.player.mode != GameMode::Spectator {
                if self.camera.guns.operable().is_some() {
                    wide = self.camera.guns.crosshair().filter(|_| self.gui.as_ref().is_some_and(|g| g.page.is_none()));
                    flags |= (wide.is_some() as u32) << 3;
                } else {
                    flags |= 2;
                }
            }
            // 夜视（GameRenderer.getNightVisionScale）放在小数部分：最后 10 秒一闪一闪
            let night = self.camera.game.player.vitals.effects.iter().find(|e| e.0 == sim::vitals::Effect::NightVision).map_or(0.0, |&(_, left, _)| {
                if left > 200 { 1.0 } else { 0.7 + (left as f32 * std::f32::consts::PI * 0.2).sin() * 0.3 }
            });
            attrs[11][3] = flags as f32 + night * 0.99;
            // 动态准星偏多少像素：两个数压在一起
            let (w, h) = self.renderer.as_ref().map_or((16, 9), |r| r.extent());
            let [x, y] = self.camera.crosshair(&WorldView(&self.streamer), cam_pos, &input.camera, aspect).unwrap_or([0.0; 2]);
            let px = |v: f32, n: u32| (v * n as f32 * 0.5).round().clamp(-2047.0, 2047.0) + 2048.0;
            // 森罗烧烤 NumbCrosshairMixin：麻的时候准星绕着屏幕中心转圈（半径 24 个界面像素）
            let (nx, ny) = if self.camera.game.player.vitals.has(sim::vitals::Effect::Numb) {
                let a = START.elapsed().as_nanos() as f64 * 2.2e-9;
                let k = 24.0 * self.gui.as_ref().map_or(1, |g| g.scale) as f64;
                ((a.cos() * k).round() as f32, (a.sin() * k).round() as f32)
            } else {
                (0.0, 0.0)
            };
            attrs[5][3] = wide.unwrap_or((px(x, w) + nx).clamp(1.0, 4095.0) * 4096.0 + (px(-y, h) + ny).clamp(1.0, 4095.0));
            // 头在什么里面：1 水 2 岩浆 3 细雪
            let view = WorldView(&self.streamer);
            let c = cam_pos.floor().as_ivec3();
            let snow = world::blocks::reg().block(sim::Blocks::block(&view, c.x, c.y, c.z)).name == "powder_snow";
            let p = &self.camera.game.player;
            attrs[11][0] = match interact::fluid_at(&view, cam_pos) {
                Some(f) if f.lava() && p.mode != GameMode::Spectator => 2.0,
                Some(f) if f.water() => 1.0,
                _ if snow && p.mode != GameMode::Spectator => 3.0,
                _ => 0.0,
            };
            attrs[11][1] = if p.mode == GameMode::Spectator { 1.0 } else { p.water_vision() };
            let sky = (1.0 - self.camera.game.lv.sky_darken() as f32 / 15.0).max(0.1);
            // 头顶还有几格水
            let top = (0..64).take_while(|&k| sim::fluid::fluid_of(sim::Blocks::block(&view, c.x, c.y + 1 + k, c.z)).is_some()).count();
            attrs[11][2] = top as f32 + (eye_light[0] * sky).max(eye_light[1]).clamp(0.15, 0.95);
        }
        let env = gfx::Environment {
            sun_dir: sun,
            moon_dir: moon,
            day_fraction: game::time::day_fraction(now_time),
            world_ticks: now_time,
            real_seconds: self.app_start.elapsed().as_secs_f64(),
            dt,
            cam_pos: [cam_pos.x, cam_pos.y, cam_pos.z],
            fov_y: input.camera.fov_y,
            attrs,
        };
        if self.renderer.as_ref().is_some_and(|r| r.pack_name().is_some()) {
            let scene = self.pack_scene(&input, &env);
            if let Some(r) = &mut self.renderer {
                r.set_pack_scene(scene);
            }
        }
        (input, env)
    }

    /// 光影包这一帧要知道的（shaderpack::values）。
    fn pack_scene(&self, input: &FrameInput, env: &gfx::Environment) -> gfx::pack::Scene {
        let (cam, p, a) = (&input.camera, &self.camera.game.player, &env.attrs);
        let pos = glam::DVec3::from(env.cam_pos);
        let pt = self.camera.pt();
        let eye = p.pos_at(pt as f64) + glam::DVec3::Y * p.eye_height_at(pt) as f64;
        let light = |v: glam::DVec3| {
            let (s, b) = self.streamer.light_at(v.x.floor() as i32, v.y.floor() as i32, v.z.floor() as i32);
            [b as i32, s as i32]
        };
        let levels = self.camera.replica.level.weather.levels(pt);
        let climate = self.streamer.climate(pos.x.floor() as i32, pos.z.floor() as i32);
        let screen = self.renderer.as_ref().map_or((16, 9), |r| r.extent());
        let height = self.streamer.height();
        let mut s = gfx::pack::Scene {
            camera: pos,
            eye,
            view: cam.view,
            fov_y: cam.fov_y,
            screen: [screen.0, screen.1],
            far: (self.view * 16) as f32,
            dh_far: self.lod_reach(),
            dh_close: self.lod.gaps(),
            dt: env.dt,
            sun_angle: a[8][0],
            moon_angle: a[8][1],
            moon_phase: a[8][3] as i32,
            world_time: env.world_ticks.rem_euclid(24000.0) as i32,
            world_day: env.world_ticks.div_euclid(24000.0) as i32,
            rain: levels[0],
            thunder: levels[1],
            sky_color: [a[0][0], a[0][1], a[0][2]],
            fog_color: [a[1][0], a[1][1], a[1][2]],
            fog_start: a[9][0],
            fog_end: a[9][1],
            eye_light: light(eye),
            light: gfx::pack::LightMap {
                sky_factor: a[7][0],
                block_factor: a[7][3],
                block_tint: [a[5][0], a[5][1], a[5][2]],
                sky_color: [a[3][0], a[3][1], a[3][2]],
                ambient: [a[4][0], a[4][1], a[4][2]],
                ..Default::default()
            },
            eye_in: a[11][0] as i32,
            night_vision: a[11][3].fract() / 0.99,
            star_angle: a[8][2],
            star_brightness: a[7][1],
            sunset: a[6],
            min_y: height.min_y(),
            height: height.height(),
            logical_height: height.height(),
            sea_level: 63,
            cloud_height: a[7][2],
            temperature: climate.temp,
            rainfall: if climate.rain { 0.4 } else { 0.0 },
            precipitation: if !climate.rain { 0 } else if climate.cold(pos.y as i32) { 2 } else { 1 },
            health: [p.vitals.health / 20.0, 20.0],
            hunger: p.vitals.food as f32 / 20.0,
            sneaking: p.crouching,
            sprinting: p.sprinting,
            on_ground: p.on_ground,
            burning: p.vitals.fire > 0,
            hurt: p.vitals.hurt_time > 0,
            spectator: p.mode == GameMode::Spectator,
            elytra: p.elytra,
            swimming: p.swimming,
            first_person: self.camera.camera_type == camera::CameraType::FirstPerson,
            hide_gui: self.hide_gui,
            body_yaw: p.y_body_rot,
            brightness: self.options.gamma,
            ..Default::default()
        };
        let inv = &self.camera.game.inv;
        let hands = [inv.selected_stack(), inv.offhand].map(|h| h.map(|h| (h.name(), shaderpacks::light_of(h.id))));
        s.held = self.packs.held.values(hands);
        shaderpacks::clock(&mut s);
        s
    }

    /// 枪：“枪名[,动作…]”，截图检查用。off=副手的枪、with=配件+配件；aim、fire、reload、inspect、walk、third、front、drop；shot=第几刻拍（默认 60，换弹、开界面都在那以后）。
    fn guns_scene(&mut self, spec: &str) {
        use guns::{Press, stack};
        let mut words = spec.split(',');
        let name = words.next().unwrap_or_default();
        let words: Vec<_> = words.collect();
        let of = |k: &str| words.iter().find_map(|w| w.strip_prefix(k));
        let on = |k: &str| words.contains(&k);
        let item = |n: &str| sim::item::Stack::named(n, 1).unwrap_or_else(|| panic!("没有 {n}"));
        let c = &mut self.camera;
        if self.edit_test.0 == 1 {
            self.edit_test.0 = 2;
            c.game.player.set_mode(GameMode::Creative);
            c.game.player.flying = false;
            let mut s = item(name);
            if let Some(w) = of("with=") {
                stack::change(&mut s, |b| {
                    for n in w.split('+') {
                        b.parts.push((*stack::fresh(item(n).id)).clone());
                    }
                    b.settle();
                });
            }
            c.game.inv.items[1] = Some(s);
            c.game.inv.offhand = of("off=").map(item);
            if on("third") || on("front") {
                c.cycle_camera();
            }
            if on("front") {
                c.cycle_camera();
            }
            let p = c.game.player.pos.floor().as_ivec3();
            let wall = world::reg().default_of("oak_planks").unwrap();
            for x in -5..6 {
                for y in 0..5 {
                    self.streamer.set_block(p.x + x, p.y + y, p.z + 14, wall);
                }
            }
            if on("cows") {
                for x in -1..2 {
                    c.game.mobs.spawn(sim::mob::Kind::Cow, c.game.player.pos + glam::DVec3::new(x as f64 * 1.6, 0.0, 6.0), false, false);
                }
            }
            if on("drop") {
                for (k, n) in [name, "ammo556", "grenade", "acog", "ak47", "printer"].into_iter().enumerate() {
                    let at = c.game.player.pos + glam::DVec3::new(k as f64 * 0.9 - 2.2, 0.3, 2.4);
                    c.game.drops.spawn_item(at, glam::DVec3::ZERO, item(n), 3000);
                }
            }
            self.edit_test.3 = Some(Instant::now());
        }
        let t = self.edit_test.3.map_or(0.0, |t| t.elapsed().as_secs_f32());
        let was = std::mem::replace(&mut self.edit_test.1, t);
        let mut at = |s: f32, k: &str, p: Press| {
            if on(k) && was < s && t >= s {
                c.guns.press(p);
            }
        };
        at(3.5, "aim", Press::Right(true));
        at(3.5, "reload", Press::Reload);
        at(3.5, "inspect", Press::Inspect);
        at(4.5, "fire", Press::Left(true));
        at(8.0, "late", Press::Left(true));
        if on("walk") {
            c.act(Act::Forward, t > 3.5);
        }
        // 改枪界面；打印机：print=第几条配方（创造也要材料，先给够）
        let opened = self.gui.as_ref().is_some_and(|g| g.page.is_some());
        if on("parts") && t > 3.5 && !opened {
            for (k, n) in ["acog", "ak_suppressor", "m203launcher", "stubbygrip"].into_iter().enumerate() {
                self.camera.game.inv.items[10 + k * 3] = sim::item::Stack::named(n, 1);
            }
            self.do_act(Act::Attachments);
            if let Some(g) = self.gui.as_mut() {
                let h = g.size.1 / 2.0;
                g.mouse = (g.size.0 / 2.0 - 170.0, h - 125.0 + 37.0);
            }
        }
        if let Some(k) = of("print=") {
            let at = self.camera.game.player.pos.floor().as_ivec3() + glam::IVec3::new(-1, 0, 3);
            if self.edit_test.0 == 2 {
                self.edit_test.0 = 3;
                for (i, n) in ["printer", "workstation"].into_iter().enumerate() {
                    let id = world::reg().with(world::reg().default_of(n).unwrap(), "facing", "north");
                    interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut self.camera.game.lv, |e| e.set(at + glam::IVec3::X * 2 * i as i32, id));
                }
            }
            if k != "no" && !opened && self.camera.guns.printers.at(at) == Some(guns::printer::At::Idle) {
                for (i, (n, c)) in guns::data::data().prints[k.parse::<usize>().unwrap()].need.iter().enumerate() {
                    self.camera.game.inv.items[10 + i] = guns::ui::choices(n)[0].with((*c).min(64) as u8);
                }
                self.open_block(sim::uses::Menu::Print(at));
            }
            if opened && let Some(g) = self.gui.as_mut() {
                let [l, u] = [((g.size.0 - 312.0) / 2.0).floor(), ((g.size.1 - 151.0) / 2.0).floor()];
                let k: usize = k.parse().unwrap();
                // 靠后的配方先滚到看得见
                let down = (k / 6).saturating_sub(6);
                let mut click = |g: &mut gui::Gui, x: f32, y: f32, roll: usize| {
                    g.mouse = (l + x, u + y);
                    let mut page = g.page.take().unwrap();
                    let mut out = Vec::new();
                    for e in [guns::ui::In::Wheel(-(roll as f32)), guns::ui::In::Down(0, false)] {
                        page.input(g, &mut Port::new(&mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod)), e, self.camera.guns.now, &mut || None, &mut out);
                    }
                    g.page = Some(page);
                    out
                };
                let out = match self.edit_test.0 {
                    3 => click(g, 12.0 + (k % 6) as f32 * 18.0, 22.0 + (k / 6 - down) as f32 * 18.0, down),
                    4 if on("make") => click(g, 270.0, 125.0, 0),
                    _ => Vec::new(),
                };
                self.edit_test.0 = (self.edit_test.0 + 1).min(9);
                self.page_out(out);
            }
        }
    }

    /// 火把、蜡烛、箱盖、潜影盒、钟。
    fn lids_scene(&mut self) {
        use glam::IVec3;
        let r = world::blocks::reg();
        let mut list = Vec::new();
        let mut put = |x: i32, y: i32, z: i32, n: &str, props: &[(&str, &str)]| {
            let id = props.iter().fold(r.default_of(n).unwrap_or(world::STONE), |id, (k, v)| r.with(id, k, v));
            list.push(([x, y, z], id));
        };
        let north = [("facing", "north")];
        put(0, 64, 4, "chest", &[("facing", "north"), ("type", "left")]);
        put(1, 64, 4, "chest", &[("facing", "north"), ("type", "right")]);
        put(3, 64, 4, "ender_chest", &north);
        put(-2, 64, 4, "copper_chest", &[("facing", "east")]);
        put(5, 64, 4, "lime_shulker_box", &[("facing", "up")]);
        put(-4, 64, 4, "bell", &[("facing", "north"), ("attachment", "floor")]);
        put(7, 64, 4, "torch", &[]);
        put(8, 64, 4, "redstone_torch", &[]);
        put(-6, 64, 4, "lime_candle", &[("candles", "4"), ("lit", "true")]);
        put(-7, 64, 4, "campfire", &[("lit", "true"), ("facing", "north")]);
        put(-9, 64, 4, "furnace", &[("facing", "north"), ("lit", "true")]);
        put(9, 64, 4, "end_rod", &[("facing", "up")]);
        for x in -3..4 {
            for z in 5..8 {
                put(x, 69, z, if x < 0 { "cherry_leaves" } else { "oak_leaves" }, &[("persistent", "true")]);
            }
        }
        self.streamer.set_blocks(&list);
        for x in [0, 1, 3, -2, 5] {
            self.fx.lids.open(IVec3::new(x, 64, 4), true);
        }
        self.fx.lids.ring(IVec3::new(-4, 64, 4), 5);
    }

    /// 树苗长大的几个阶段、几种大树；第 100 刻砍断中间那棵。
    /// 展示框、盔甲架、拴绳、鞍、蜜蜂、地图、滑翔、烟花各摆一份（截图检查用）。
    fn things_scene(&mut self, what: &str) {
        use glam::{DVec3, IVec3};
        use sim::item::{Burst, Firework, Stack, firework_id};
        use sim::mob::{Kind, flag, leash::Tie};
        use sim::things::{Frame, Stand};
        let r = world::blocks::reg();
        let st = |n: &str| Stack::named(n, 1);
        let c = &mut self.camera;
        for x in -8..=8 {
            for y in 64..70 {
                self.streamer.set_block(x, y, 10, r.default_of("oak_planks").unwrap());
            }
        }
        let mut map = sim::map::Map::new(0.0, 0.0, 0);
        let edit = WorldEdit(&mut self.streamer, &self.lod);
        let view = interact::Sight(&edit);
        for _ in 0..16 {
            map.update(&view, DVec3::new(20.0, 64.0, 20.0));
        }
        let id = c.game.lv.add_map(map);
        let chart = st("filled_map").map(|s| Stack { tag: id, ..s });
        let wall = [st("diamond_pickaxe"), st("compass"), st("clock"), chart, st("oak_log"), st("poppy"), None, st("elytra"), st("firework_rocket"), st("saddle")];
        for (i, item) in wall.into_iter().enumerate() {
            for (y, glow, rot) in [(67, false, 0), (65, true, i as u8 % 8)] {
                c.game.lv.frames.push(Frame { pos: IVec3::new(5 - i as i32, y, 9), dir: 5, glow, item, rot });
            }
        }
        for (k, item) in [st("iron_sword"), chart].into_iter().enumerate() {
            c.game.lv.frames.push(Frame { pos: IVec3::new(k as i32 * 2, 64, 6), dir: 2, glow: false, item, rot: 0 });
        }
        let gear = [[None, None, None], [st("elytra"), st("carved_pumpkin"), None], [None, st("creeper_head"), None], [st("elytra"), st("player_head"), None], [st("jpc"), st("gpngv_nato_wood"), st("ghillie_legs_jungle")]];
        for (i, gear) in gear.into_iter().enumerate() {
            let pos = DVec3::new(-6.5 + i as f64 * 1.5, 64.0, 7.5);
            c.game.lv.stands.push(Stand { pos, old: pos, vel: DVec3::ZERO, yaw: 180.0 + i as f32 * 45.0, gear, hit: 0, on_ground: true, key: 0 });
        }
        c.game.mobs = sim::mob::Mobs::new(5);
        c.game.mobs.set_hooks(hooks::shared());
        c.game.mobs.freeze = what != "ride";
        let post = IVec3::new(7, 64, 4);
        self.streamer.set_block(post.x, post.y, post.z, r.default_of("oak_fence").unwrap());
        let mut last = 0;
        for (i, k) in [Kind::Cow, Kind::Pig, Kind::Sheep, Kind::Pig].into_iter().enumerate() {
            let id = c.game.mobs.spawn(k, DVec3::new(4.5 + i as f64 * 2.0, 64.0, 1.5 + (i % 2) as f64 * 5.0), false, false);
            let n = c.game.mobs.find(id).unwrap();
            let m = &mut c.game.mobs.list[n];
            (m.yaw, m.yaw_o, m.head, m.head_o, m.peck, m.on_ground) = (120.0, 120.0, 120.0, 120.0, 200, true);
            m.leash = Some(if i == 3 { Tie::Mob(last) } else { Tie::Post(post) });
            m.set(flag::SADDLE, k == Kind::Pig);
            last = id;
        }
        for i in 0..5 {
            let id = c.game.mobs.spawn(Kind::Bee, DVec3::new(-5.0 + i as f64 * 1.2, 65.2, 3.5), i == 3, false);
            let n = c.game.mobs.find(id).unwrap();
            let m = &mut c.game.mobs.list[n];
            (m.yaw, m.yaw_o, m.head, m.head_o) = (160.0, 160.0, 160.0, 160.0);
            m.set(flag::NECTAR, i == 1 || i == 4);
            m.set(flag::STUNG, i == 4);
            m.target = if i == 2 { 1 } else { 0 };
        }
        for (i, n) in ["beehive", "bee_nest"].into_iter().enumerate() {
            let id = r.with(r.with(r.default_of(n).unwrap(), "honey_level", "5"), "facing", "north");
            self.streamer.set_block(-9 - i as i32 * 2, 65, 5, id);
        }
        let big = Firework { flight: 1, bursts: vec![Burst { shape: 1, colors: vec![0xB3312C, 0xEB8844], fade: vec![0x6689D3], trail: true, twinkle: true }, Burst { shape: 2, colors: vec![0xF0F0F0], ..Default::default() }] };
        let rocket = Stack::named("firework_rocket", 64).map(|s| Stack { tag: firework_id(&big), ..s });
        c.game.inv.items[..9].copy_from_slice(&[chart, st("compass"), st("clock"), rocket, st("lead"), st("saddle"), st("item_frame"), st("armor_stand"), st("carrot_on_a_stick")]);
        c.game.inv.items[10] = st("honeycomb");
        c.game.inv.items[11] = st("honey_bottle");
        c.game.inv.items[12] = st("map");
        c.game.inv.selected = 4;
        c.game.inv.offhand = None;
        match what {
            "map" | "map1" => {
                c.game.inv.selected = 0;
                c.game.inv.offhand = if what == "map1" { st("clock") } else { None };
            }
            "glide" => {
                c.game.inv.armor[2] = st("elytra");
                c.game.player.set_mode(GameMode::Survival);
                c.game.player.flying = false;
                c.game.player.pos.y += 150.0;
                c.game.player.old_pos = c.game.player.pos;
                c.game.player.delta = DVec3::new(0.0, -0.2, 1.0);
                c.camera_type = camera::CameraType::ThirdBack;
                c.game.player.gliding = 1;
            }
            "ride" => {
                let at = c.game.player.pos;
                let id = c.game.mobs.spawn(Kind::Pig, at, false, false);
                let n = c.game.mobs.find(id).unwrap();
                c.game.mobs.list[n].set(flag::SADDLE, true);
                c.game.player.set_mode(GameMode::Survival);
                c.game.player.flying = false;
                c.game.inv.selected = 8;
                c.game.ride = Some(id);
                c.camera_type = camera::CameraType::ThirdBack;
            }
            _ => {}
        }
    }

    /// 戴上饰品看样子。
    fn curio_scene(&mut self, what: &str) {
        use inventory::Stack;
        let st = |n: &str| Stack::named(n, 1);
        let c = &mut self.camera;
        let gun = |n: &str| st(n).map(|s| Stack { tag: guns::stack::tag(&guns::stack::fresh(s.id)), ..s });
        let mut paper = sim::map::Map::new(0.0, 0.0, 0);
        let edit = WorldEdit(&mut self.streamer, &self.lod);
        (0..16).for_each(|_| paper.update(&interact::Sight(&edit), c.game.player.pos));
        let tag = c.game.lv.add_map(paper);
        let map = st("filled_map").map(|s| Stack { tag, ..s });
        c.game.inv.curios.slots = [if what == "wings" { st("elytra") } else { gun("ak47") }, gun("glock17"), map, st("compass"), st("clock"), None, None, None, None, None];
        c.game.inv.items[..5].copy_from_slice(&[st("elytra"), gun("m1911a1"), gun("awm"), st("clock"), st("stone")]);
        c.game.player.set_mode(if what == "creative" { GameMode::Creative } else { GameMode::Survival });
        c.game.player.flying = false;
        c.game.inv.selected = 4;
        // wb-…：穿一身 WarBorn（wb-nvg… 夜视仪放下）
        let what = if let Some(rest) = what.strip_prefix("wb-") {
            let nvg = rest.starts_with("nvg");
            let rest = rest.trim_start_matches("nvg").trim_start_matches('-');
            let tagged = |n: &str, t: u32| st(n).map(|s| Stack { tag: t, ..s });
            c.game.inv.armor[3] = tagged("gpngv_nato_wood", nvg as u32);
            c.game.inv.armor[2] = st("jpc");
            c.game.inv.armor[1] = st("ghillie_legs_jungle");
            c.game.inv.curios.slots[crate::curio::BACK] = tagged("reb_backpack_green", 1);
            c.game.inv.curios.slots[crate::curio::ARMS] = st("arm_bandage");
            c.game.inv.items[4] = st("binocular");
            rest
        } else {
            what
        };
        match what {
            "gui" => {
                self.open_inventory();
                if let Some(s) = self.gui.as_mut().and_then(|g| g.screen.as_mut()) {
                    s.wear(true);
                }
            }
            "creative" => {
                self.open_inventory();
                if let Some(s) = self.gui.as_mut().and_then(|g| g.screen.as_mut()) {
                    s.wear(true);
                    s.wear(false);
                }
            }
            "back" | "wings" => c.camera_type = camera::CameraType::ThirdBack,
            "front" => c.camera_type = camera::CameraType::ThirdFront,
            "side" => {
                c.camera_type = camera::CameraType::ThirdBack;
                (c.game.player.y_body_rot, c.game.player.y_body_rot_o) = (-50.0, -50.0);
            }
            _ => {}
        }
    }

    /// 家具摆满三排，接上电；what = 打开哪个界面。
    fn home_scene(&mut self, what: &str) {
        use glam::{DVec3, IVec3};
        use inventory::Stack;
        use sim::uses::Menu;
        let r = world::blocks::reg();
        let mut list = Vec::new();
        let mut at = std::collections::HashMap::new();
        let mut put = |x: i32, y: i32, z: i32, n: &'static str, props: &[(&str, &str)]| {
            let id = props.iter().fold(r.with(r.default_of(n).unwrap_or_else(|| panic!("{n}")), "facing", "south"), |id, (k, v)| r.with(id, k, v));
            list.push(([x, y, z], id));
            at.insert(n, IVec3::new(x, y, z));
        };
        for x in -10..11 {
            for y in 64..68 {
                put(x, y, 13, "white_concrete", &[]);
            }
        }
        for (i, n) in ["oak_chair", "yellow_sofa", "red_stool", "oak_drawer", "birch_storage_cabinet", "oak_crate", "oak_storage_jar", "workbench", "oak_mail_box", "post_box", "red_trampoline", "azalea_hedge", "oak_lattice_fence", "door_mat", "stone_stepping_stones", "light_electricity_generator", "recycle_bin", "red_grill", "blue_cooler"].into_iter().enumerate() {
            put(i as i32 - 9, 64, 5, n, &[]);
        }
        for (i, n) in ["oak_table", "oak_desk", "oak_kitchen_drawer", "oak_kitchen_cabinetry", "oak_kitchen_sink", "light_stove", "light_freezer", "white_kitchen_storage_cabinet", "cherry_kitchen_cabinetry", "spruce_kitchen_cabinetry", "oak_toilet", "oak_basin", "dark_oak_drawer"].into_iter().enumerate() {
            put(i as i32 - 8, 64, 9, n, &[]);
        }
        for (x, n) in [(-8, "plate"), (-7, "computer"), (-6, "light_microwave"), (-5, "light_toaster"), (-3, "frying_pan"), (-2, "light_fridge"), (0, "oak_cutting_board"), (4, "television"), (1, "white_lamp")] {
            put(x, 65, 9, n, &[]);
        }
        put(-3, 67, 9, "light_range_hood", &[]);
        put(6, 65, 12, "dark_lightswitch", &[("face", "wall"), ("facing", "north")]);
        put(7, 65, 12, "doorbell", &[("facing", "north")]);
        put(2, 68, 8, "oak_dark_ceiling_fan", &[("facing", "down")]);
        put(-6, 68, 8, "light_ceiling_light", &[("face", "ceiling")]);
        put(7, 64, 9, "oak_bath", &[("type", "bottom")]);
        put(7, 64, 10, "oak_bath", &[("type", "head")]);
        self.streamer.set_blocks(&list);
        let c = &mut self.camera;
        for (p, _) in &list {
            let p = IVec3::from(*p);
            c.game.lv.adopt(p, self.streamer.block(p.x, p.y, p.z).unwrap_or(world::AIR));
        }
        let st = |n: &str, k: u8| Stack::named(n, k);
        let mats: Vec<Vec<u8>> = serde_json::from_slice(assets::extra("furniture_mats.json").unwrap()).unwrap();
        let mut fill = |n: &str, l: &[(usize, Option<Stack>)]| {
            let b = c.game.lv.entities.get_mut(&at[n]).unwrap_or_else(|| panic!("{n}"));
            l.iter().for_each(|(i, s)| b.items[*i] = *s);
        };
        fill("light_electricity_generator", &[(0, st("coal", 20))]);
        fill("light_stove", &[(0, st("beef", 5)), (1, st("raw_vegetable_pizza", 2)), (3, st("cooked_beef", 2))]);
        fill("light_freezer", &[(0, st("water_bucket", 1))]);
        fill("light_microwave", &[(0, st("potato", 4))]);
        fill("recycle_bin", &[(0, st("cobblestone", 40))]);
        fill("workbench", &[(0, st("oak_planks", 64)), (1, st("stick", 30)), (2, st("iron_ingot", 9))]);
        fill("post_box", &[(0, st("apple", 3))]);
        fill("plate", &[(0, st("cooked_beef", 1))]);
        fill("frying_pan", &[(0, st("beef", 1))]);
        fill("oak_cutting_board", &[(0, st("bread_slice", 1)), (1, st("cheese", 1)), (2, st("bread_slice", 1))]);
        fill("red_grill", &[(0, st("charcoal", 1)), (9, st("beef", 1)), (10, st("porkchop", 1)), (12, st("chicken", 1))]);
        fill("light_toaster", &[(0, st("bread_slice", 1))]);
        fill("oak_storage_jar", &[(0, st("cookie", 1)), (1, st("cookie", 1)), (2, st("cookie", 1)), (3, st("cookie", 1))]);
        c.game.lv.entities.get_mut(&at["door_mat"]).unwrap().home().image.clone_from(&mats[1]);
        c.game.lv.entities.get_mut(&at["television"]).unwrap().home().channel = 9;
        c.game.lv.entities.get_mut(&at["oak_mail_box"]).unwrap().home().name = "我家".into();
        for n in ["oak_kitchen_sink", "oak_bath", "oak_basin"] {
            let h = c.game.lv.entities.get_mut(&at[n]).unwrap().home();
            (h.fluid, h.amount) = (sim::furniture::water::WATER, 1000);
        }
        interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut c.game.lv, |e| {
            let mut last = at["light_electricity_generator"];
            for n in ["recycle_bin", "workbench", "light_stove", "light_freezer", "light_microwave", "light_toaster", "computer", "television", "oak_dark_ceiling_fan", "light_ceiling_light", "dark_lightswitch", "doorbell"] {
                e.wire_up(Some(last), at[n], true);
                last = at[n];
            }
            for n in ["light_electricity_generator", "light_stove", "light_freezer", "light_microwave", "recycle_bin"] {
                e.toggle_power(at[n]);
            }
            e.pick_recipe(at["workbench"], 1);
        });
        let mat = Stack { tag: sim::furniture::mat_id(&mats[2]), ..st("door_mat", 1).unwrap() };
        c.game.inv.items[..9].copy_from_slice(&[st("wrench", 1), st("spatula", 1), st("knife", 1), Some(mat), st("television_remote", 1), st("light_stove", 1), st("oak_chair", 1), st("cheese_sandwich", 3), st("raw_meatlovers_pizza", 1)]);
        c.game.inv.selected = if what == "wires" { 0 } else { 8 };
        let dev = |n: &str| Some(Menu::Device(at[n]));
        let open = match what {
            "generator" => dev("light_electricity_generator"),
            "stove" => dev("light_stove"),
            "freezer" => dev("light_freezer"),
            "microwave" => dev("light_microwave"),
            "recycle" => dev("recycle_bin"),
            "bench" => dev("workbench"),
            "post" => dev("post_box"),
            "paint" => Some(Menu::Paint(at["door_mat"])),
            "name" => Some(Menu::Name(at["oak_mail_box"])),
            n if n.starts_with("computer") => Some(Menu::Computer(at["computer"])),
            "crate" => Some(Menu::Chest(at["oak_crate"], None)),
            _ => None,
        };
        if let Some(n) = what.strip_prefix("sit_") {
            let pos = at[n];
            c.game.seat = Some(interact::Seat { pos, at: pos.as_dvec3() + DVec3::new(0.5, 10.0 / 16.0, 0.5), yaw: Some(180.0), entity: None });
            c.camera_type = camera::CameraType::ThirdFront;
            (c.game.player.y_rot, c.game.player.x_rot) = (180.0, 15.0);
        }
        if let Some(m) = open {
            c.game.player.pos = m.pos().as_dvec3() + DVec3::new(0.5, 0.0, -2.0);
            self.home_open = Some(m);
        }
    }

    /// `--ui-test windows`（openspec 变更 mod-registry 任务 13.1）：在 (-6..=6, 64..=65, 0) 摆一排窗户模组的方块（平开窗开关、
    /// 连体窗一行、竖排窗、百叶窗、窗帘、护窗板、哥特窗、箭孔、马赛克玻璃和玻璃板、单向玻璃），状态直接写好、不走放置。
    /// 相机用 `--start` 放（截图脚本放在 (0.5, 64, 6.5) 朝北）。窗户模组没装时少的那几格写一行说明。
    fn windows_scene(&mut self) {
        let r = world::blocks::reg();
        let row: [(i32, i32, &str); 22] = [
            (-6, 64, "mcwwindows:oak_window2[facing=north,windowstate=closed]"),
            (-6, 65, "mcwwindows:oak_window2[facing=north,windowstate=locked]"),
            (-5, 64, "mcwwindows:oak_window2[facing=north,windowstate=open_left]"),
            (-4, 64, "mcwwindows:oak_window2[facing=north,windowstate=open_right]"),
            (-3, 64, "mcwwindows:oak_window[facing=north,part=bot_r]"),
            (-2, 64, "mcwwindows:oak_window[facing=north,part=bot_l]"),
            (-3, 65, "mcwwindows:oak_window[facing=north,part=top_r]"),
            (-2, 65, "mcwwindows:oak_window[facing=north,part=top_l]"),
            (-1, 64, "mcwwindows:oak_pane_window[facing=north,part=above,windowstate=closed]"),
            (-1, 65, "mcwwindows:oak_pane_window[facing=north,part=below,windowstate=open_left]"),
            (0, 64, "mcwwindows:oak_blinds[facing=south,blindsstate=closed,part=top]"),
            (0, 65, "mcwwindows:oak_blinds[facing=south,blindsstate=raised,part=bottom]"),
            (1, 64, "mcwwindows:red_curtain[facing=east,tied=left]"),
            (1, 65, "mcwwindows:oak_curtain_rod[facing=south]"),
            (2, 64, "mcwwindows:oak_shutter[facing=east,open=false,hinge=left]"),
            (2, 65, "mcwwindows:oak_shutter[facing=east,open=true,hinge=right]"),
            (3, 64, "mcwwindows:end_brick_gothic[facing=south,open=false,part=top]"),
            (3, 65, "mcwwindows:end_brick_gothic[facing=south,open=true,part=bottom]"),
            (4, 64, "mcwwindows:prismarine_brick_arrow_slit[facing=west,part=base]"),
            (5, 64, "mcwwindows:white_mosaic_glass[part=base]"),
            (5, 65, "mcwwindows:white_mosaic_glass_pane[east=true,west=true]"),
            (6, 64, "mcwwindows:one_way_glass[facing=west]"),
        ];
        let mut list = Vec::with_capacity(row.len());
        for (x, y, spec) in row {
            match r.parse(spec) {
                Some(id) if r.block_ident(id).namespace() == "mcwwindows" => list.push(([x, y, 0], id)),
                _ => eprintln!("窗户测试视图：没有方块 {spec}（窗户模组没装？）"),
            }
        }
        self.streamer.set_blocks(&list);
    }

    /// 窗户试玩（`--ui-test windows-play:<place|use|dig>`，mod-registry 13.5）：创造模式拿着窗户，走玩家真实的放置、右键、
    /// 挖掘（右键在同一次里按下松开 `Act::Use`、左键按住 `Act::Attack`），每一步前把玩家挪到那一格前面、对准。`place` 只放，
    /// `use` 放完再右键，`dig` 再换生存模式拿铁斧挖几个。做完打印这一带每格的方块和地上的掉落物，截一张图；配 `--out` 时
    /// 截完退出，出过错（缺物品、挖不掉、步骤名不认得）退出码是 1。
    fn windows_play_start(&mut self, step: &str) {
        use PlayDo::*;
        let mut errors = 0;
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
        // 通用准备给的副手基岩、地上的草方块掉落都清掉：主手不管时右键会改用副手，掉落物会混进打印
        c.game.inv.items = [None; 36];
        c.game.inv.offhand = None;
        c.game.drops.list.clear();
        for (i, n) in ["mcwwindows:oak_window2", "mcwwindows:oak_window", "mcwwindows:oak_blinds", "mcwwindows:oak_shutter", "mcwwindows:red_curtain", "mcwwindows:end_brick_gothic", "iron_axe"].into_iter().enumerate() {
            c.game.inv.items[i] = sim::item::Stack::named(n, 16);
            if c.game.inv.items[i].is_none() {
                eprintln!("窗户试玩：没有物品 {n}");
                errors += 1;
            }
        }
        let v = glam::IVec3::new;
        let mut s = Vec::new();
        if matches!(step, "place" | "use" | "dig") {
            // 竖排平开窗三格、连体窗一行三格、两个并排的百叶窗、护窗板、窗帘、两个并排的哥特窗
            s.extend((64..=66).map(|y| Place(0, v(-4, y, 0))));
            s.extend((-2..=0).map(|x| Place(1, v(x, 64, 0))));
            s.extend([Place(2, v(2, 64, 0)), Place(2, v(3, 64, 0)), Place(3, v(5, 64, 0)), Place(4, v(7, 64, 0)), Place(5, v(9, 64, 0)), Place(5, v(10, 64, 0))]);
        } else {
            eprintln!("窗户试玩：不认得步骤 {step}（只有 place、use、dig）");
            errors += 1;
        }
        if matches!(step, "use" | "dig") {
            // 空手右键：竖排中间那格、左边的百叶窗、护窗板、窗帘、左边的哥特窗
            s.extend([Use(v(-4, 65, 0)), Use(v(2, 64, 0)), Use(v(5, 64, 0)), Use(v(7, 64, 0)), Use(v(9, 64, 0))]);
        }
        if step == "dig" {
            s.extend([Survival, Dig(6, v(-4, 66, 0)), Dig(6, v(3, 64, 0)), Dig(6, v(5, 64, 0)), Dig(6, v(-2, 64, 0))]);
        }
        self.win_play = Some(WinPlay { script: s, at: 0, last: u64::MAX, held: None, was: world::AIR, done: None, shot: false, errors });
    }

    /// 窗户试玩每刻走一步（见 [`Self::windows_play_start`]）。
    fn windows_play(&mut self) {
        let Some(mut p) = self.win_play.take() else { return };
        let t = self.camera.game.ticks;
        if t != p.last {
            p.last = t;
            self.windows_play_tick(&mut p, t);
        }
        self.win_play = Some(p);
    }

    fn windows_play_tick(&mut self, p: &mut WinPlay, t: u64) {
        use glam::DVec3;
        // 玩家站到 `stand`，看向 `target`（原版约定：yaw 0 朝 +z、-90 朝 +x，pitch 正数往下）。
        fn aim(c: &mut Controller, stand: DVec3, target: DVec3) {
            c.game.player.pos = stand;
            let d = target - (stand + DVec3::Y * c.game.player.eye_height_target() as f64);
            c.game.player.y_rot = (-d.x).atan2(d.z).to_degrees() as f32;
            c.game.player.x_rot = (-d.y).atan2(d.with_y(0.0).length()).to_degrees() as f32;
        }
        let f = |q: glam::IVec3| DVec3::new(q.x as f64, q.y as f64, q.z as f64);
        // 左键按到那格变了为止（跳刻时也按刻数算超时）
        if let Some((since, at)) = p.held {
            let gone = self.streamer.block(at.x, at.y, at.z) != Some(p.was);
            if gone || t > since + 300 {
                self.camera.act(Act::Attack, false);
                if !gone {
                    eprintln!("窗户试玩：{at} 挖了 300 刻没挖掉");
                    p.errors += 1;
                }
                p.held = None;
                p.at += 1;
            }
            return;
        }
        if let Some(&d) = p.script.get(p.at) {
            let c = &mut self.camera;
            match d {
                PlayDo::Survival => {
                    c.game.player.set_mode(GameMode::Survival);
                    c.game.player.flying = false;
                    p.at += 1;
                }
                // 点下面那格的顶面正中（BlockItem.useOn）。右键在同一次里按下松开（照 eff:world），点击排进下一刻处理，
                // 不留着按住的状态：一帧追好几刻时也不会过了右键间隔又点一次
                PlayDo::Place(slot, at) => {
                    c.game.inv.selected = slot;
                    aim(c, f(at) + DVec3::new(0.5, 0.0, 3.0), f(at) + DVec3::new(0.5, -0.01, 0.5));
                    c.act(Act::Use, true);
                    c.act(Act::Use, false);
                    p.at += 1;
                }
                // 空手（第 9 格空着）从南边对着格子中间那条线点过去
                PlayDo::Use(at) => {
                    c.game.inv.selected = 8;
                    aim(c, DVec3::new(at.x as f64 + 0.5, 64.0, at.z as f64 + 2.5), f(at) + DVec3::new(0.5, 0.5, 0.05));
                    c.act(Act::Use, true);
                    c.act(Act::Use, false);
                    p.at += 1;
                }
                PlayDo::Dig(slot, at) => {
                    c.game.inv.selected = slot;
                    aim(c, DVec3::new(at.x as f64 + 0.5, 64.0, at.z as f64 + 2.5), f(at) + DVec3::new(0.5, 0.5, 0.05));
                    p.was = self.streamer.block(at.x, at.y, at.z).unwrap_or(world::AIR);
                    c.act(Act::Attack, true);
                    p.held = Some((t, at));
                }
            }
            return;
        }
        // 做完：马上退到能看全这一排的地方（离掉落物远，捡不到），等掉落物落地，打印、截图。用 >= 判断，跳刻也不会错过
        let done = *p.done.get_or_insert_with(|| {
            aim(&mut self.camera, DVec3::new(3.0, 64.0, 9.5), DVec3::new(3.0, 64.5, 0.0));
            t
        });
        if t >= done + 40 && !p.shot {
            p.shot = true;
            let r = world::blocks::reg();
            for x in -6..=12 {
                for y in 64..=67 {
                    for z in -2..=1 {
                        if let Some(id) = self.streamer.block(x, y, z).filter(|&id| id != world::AIR) {
                            println!("窗户试玩 方块 ({x},{y},{z}) {}", r.full_id(id));
                        }
                    }
                }
            }
            for it in &self.camera.game.drops.list { // 权威的那一份：测试视图查掉在哪
                println!("窗户试玩 掉落 {} ×{} 在 ({:.1},{:.1},{:.1})", r.full_id(it.stack.id), it.stack.count, it.pos.x, it.pos.y, it.pos.z);
            }
            println!("窗户试玩 做完 {} 步（共 {} 步），模式 {:?}，出错 {} 处（方块只写和默认值不同的属性）", p.at, p.script.len(), self.camera.game.player.mode, p.errors);
            self.renderer.as_mut().unwrap().want_shot();
        }
    }

    fn farm_scene(&mut self, what: &str) {
        use glam::{DVec3, IVec3};
        use inventory::Stack;
        use sim::mob::{Kind, flag, farm::Pail};
        let r = world::blocks::reg();
        let mut list = Vec::new();
        let mut put = |x: i32, y: i32, z: i32, n: &str, props: &[(&str, &str)]| {
            list.push(([x, y, z], props.iter().fold(r.default_of(n).unwrap_or(world::STONE), |id, (k, v)| r.with(id, k, v))));
        };
        for (k, feed) in ["hay", "pig", "chicken"].into_iter().enumerate() {
            let (x, n) = (-8 + k as i32 * 3, (k + 2).to_string());
            put(x, 64, 5, "trough", &[("facing", "north"), ("feed_type", feed), ("level", &n), ("connection", "left")]);
            put(x + 1, 64, 5, "trough", &[("facing", "north"), ("feed_type", feed), ("level", "1"), ("connection", "right")]);
        }
        for (k, c) in ["empty", "milk", "water", "lava", "powder_snow"].into_iter().enumerate() {
            put(2 + k as i32, 64, 5, "placed_bucket", &[("content", c), ("level", if k == 0 { "0" } else { "3" })]);
        }
        for k in 0..4 {
            put(-8 + k * 2, 64, 3, "hay_block", &[]);
            put(-8 + k * 2, 65, 3, "laid_chicken_egg", &[("eggs", &(k + 1).to_string()), ("hatch", &(k % 3).to_string())]);
            put(1 + k, 64, 3, "bee_feeder", &[("fill", &k.to_string())]);
        }
        put(6, 64, 3, "dung_block", &[]);
        put(7, 64, 3, "chicken_cage", &[("occupied", "true"), ("facing", "north")]);
        put(8, 64, 3, "chicken_cage", &[("facing", "north")]);
        for x in 0..8 {
            put(x, 63, 8, "farmland", &[]);
            put(x, 64, 8, ["wheat", "short_weeds", "fern_weeds"][x as usize % 3], &[]);
        }
        put(0, 65, 1, "beehive", &[("facing", "north"), ("honey_level", "3")]);
        self.streamer.set_blocks(&list);
        let c = &mut self.camera;
        for p in [IVec3::new(7, 64, 3), IVec3::new(8, 64, 3)] {
            c.game.lv.adopt(p, self.streamer.block(p.x, p.y, p.z).unwrap_or(world::AIR));
        }
        if let Some(b) = c.game.lv.entities.get_mut(&IVec3::new(7, 64, 3)) {
            (b.data[0], b.data[1]) = (3, 8);
            (b.items[0], b.items[1], b.items[2]) = (Stack::named("wheat_seeds", 12), Stack::named("egg", 3), Stack::named("dung_block", 5));
        }
        c.game.mobs = sim::mob::Mobs::new(5);
        c.game.mobs.set_hooks(hooks::shared());
        c.game.mobs.freeze = true;
        c.game.mobs.add_hive(IVec3::new(0, 65, 1));
        let kinds = [Kind::Cow, Kind::Pig, Kind::Sheep, Kind::Chicken, Kind::Rat, Kind::Rat, Kind::Sparrow, Kind::Sparrow, Kind::Sparrow, Kind::Sparrow, Kind::Scarecrow];
        for (i, k) in kinds.into_iter().enumerate() {
            let pos = DVec3::new(-9.0 + i as f64 * 1.8, 64.0, 11.0);
            let id = c.game.mobs.spawn(k, pos, false, false);
            let n = c.game.mobs.find(id).unwrap();
            let m = &mut c.game.mobs.list[n];
            (m.yaw, m.yaw_o, m.head, m.head_o, m.on_ground) = (160.0, 160.0, 160.0, 160.0, true);
            if k.farm() {
                m.trust();
                (m.care.body, m.care.anim, m.peck) = (3, 20, 200);
            }
            if k == Kind::Cow {
                c.game.mobs.pails.push(Pail::new(pos, 2));
                c.game.mobs.pails.push(Pail { spilt: 20, ..Pail::new(pos + DVec3::new(0.0, 0.0, -2.0), 0) });
            }
            let m = &mut c.game.mobs.list[n];
            match i {
                5 | 7 => (m.stride, m.stride_o, m.walk) = (0.8, 0.8, 3.0),
                8 => m.set(flag::FLY, true),
                9 => m.peck = 55,
                _ if i > 3 => m.peck = 0,
                _ => {}
            }
        }
        let st = |n: &str| Stack::named(n, 1);
        c.game.inv.items[..9].copy_from_slice(&[st("wheat"), st("carrot"), st("wheat_seeds"), st("iron_sickle"), st("shepherd_staff"), st("scarecrow"), st("partial_milk_bucket_2"), st("milk_bottle"), st("bee_feeder")]);
        for (i, n) in ["mature_compost", "truffle", "fried_egg", "sugar_syrup", "chicken_cage", "trough", "dung_block", "rat_spawn_egg", "sparrow_spawn_egg", "wooden_sickle", "stone_sickle", "copper_sickle", "golden_sickle", "diamond_sickle", "partial_water_bucket_1"].into_iter().enumerate() {
            c.game.inv.items[9 + i] = st(n);
        }
        (c.game.inv.selected, c.game.inv.offhand) = (0, st("carrot"));
        match what {
            "cage" => {
                c.game.player.pos = DVec3::new(7.5, 64.0, 1.0);
                self.open_block(sim::uses::Menu::Cage(IVec3::new(7, 64, 3)));
            }
            "tip" => {
                c.tips = vec!["farm.msg.first_trusted_cow"];
                c.note = Some(("farm.msg.herding_returned", vec!["@entity.minecraft.wolf".into()]));
            }
            _ => {}
        }
    }

    fn trees_scene(&mut self, cut: bool) {
        use glam::IVec3;
        let w = &mut WorldEdit(&mut self.streamer, &self.lod);
        let lv = &mut self.camera.game.lv;
        let id = |n: &str| world::blocks::reg().default_of(n).unwrap_or(world::STONE);
        if cut {
            // 粗树干挖掉几块（看里面的木头），细的砍倒
            for p in [[0, 64, 14], [-16, 65, 20], [-16, 66, 20], [-15, 67, 20], [18, 65, 18], [19, 65, 18]] {
                interact::edit(w, lv, |e| e.dig_quiet(IVec3::from(p), None, true));
            }
            return;
        }
        let mut grow = |n: &str, x: i32, z: i32, big: bool, stage: u8| {
            interact::edit(w, lv, |e| {
                for (a, b) in [(0, 0), (1, 0), (0, 1), (1, 1)].into_iter().take(if big { 4 } else { 1 }) {
                    e.set(IVec3::new(x + a, 64, z + b), id(n));
                }
                let p = IVec3::new(x, 64, z);
                for _ in 0..200 {
                    let now = world::branch::of(e.get(p)).map_or(0, |b| b.young().map_or(4, |y| y.0));
                    if now >= stage {
                        break;
                    }
                    e.bone_meal(p, 2);
                }
            });
        };
        for k in 0..4 {
            grow("oak_sapling", -14 + k * 4, 8, false, k as u8);
        }
        grow("oak_sapling", 0, 14, false, 4);
        grow("cherry_sapling", 10, 12, false, 4);
        grow("spruce_sapling", 18, 18, true, 4);
        grow("dark_oak_sapling", -16, 20, true, 4);
        grow("birch_sapling", 6, 20, false, 4);
        grow("acacia_sapling", 22, 8, false, 4);
    }

    fn food_scene(&mut self, what: &str) {
        use glam::IVec3;
        let mut it = what.split(':').map(|v| v.parse::<usize>().unwrap_or(0));
        let (tab, from) = (it.next().unwrap_or(0), it.next().unwrap_or(0));
        let r = world::blocks::reg();
        let list: Vec<u16> = r.tabs[world::food::FIRST_TAB + tab].iter().filter_map(|&i| r.items[i as usize].block).skip(from).take(18).collect();
        let w = &mut WorldEdit(&mut self.streamer, &self.lod);
        interact::edit(w, &mut self.camera.game.lv, |e| {
            for (k, b) in list.iter().enumerate() {
                e.set(IVec3::new(-5 + (k % 6) as i32 * 2, 64, 2 + (k / 6) as i32 * 2), r.blocks[*b as usize].base);
            }
        });
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = false;
        (c.game.player.y_rot, c.game.player.x_rot) = (0.0, 35.0);
    }

    /// 农夫乐事带东西的方块：点着的炉灶上六样、煎锅、两块砧板（平放 / 刻着工具）、厨锅、帆布告示牌、蛋糕。
    fn food_be_scene(&mut self, low: bool) {
        use glam::IVec3;
        let r = world::blocks::reg();
        let id = |n: &str| r.default_of(n).unwrap_or(world::STONE);
        let st = |n: &str, k: u8| sim::item::Stack::named(n, k);
        let w = &mut WorldEdit(&mut self.streamer, &self.lod);
        interact::edit(w, &mut self.camera.game.lv, |e| {
            let stove = IVec3::new(-4, 64, 3);
            e.set(stove, r.with(r.with(id("stove"), "lit", "true"), "facing", "north"));
            for (i, n) in ["beef", "porkchop", "cod", "potato", "mutton", "chicken"].iter().enumerate() {
                e.entity(stove).items[i] = st(n, 1);
            }
            e.set(IVec3::new(-2, 64, 3), id("stove"));
            e.set(IVec3::new(-2, 65, 3), r.with(id("skillet"), "facing", "north"));
            e.entity(IVec3::new(-2, 65, 3)).items[0] = st("beef", 3);
            e.set(IVec3::new(0, 64, 3), r.with(id("cutting_board"), "facing", "north"));
            e.entity(IVec3::new(0, 64, 3)).items[0] = st("cabbage", 1);
            e.set(IVec3::new(2, 64, 3), r.with(id("cutting_board"), "facing", "north"));
            e.entity(IVec3::new(2, 64, 3)).items[0] = st("iron_pickaxe", 1);
            e.entity(IVec3::new(2, 64, 3)).home().carved = true;
            e.set(IVec3::new(4, 64, 3), id("stove"));
            e.set(IVec3::new(4, 65, 3), id("cooking_pot"));
            let words = |c: u8| {
                let mut s = sim::level::Sign::default();
                s.text[0] = ["Farmer's".into(), "Delight".into(), String::new(), "canvas".into()];
                s.color = [c, c];
                Some(Box::new(s))
            };
            e.set(IVec3::new(-2, 64, 1), r.with(id("canvas_sign"), "rotation", "8"));
            e.entity(IVec3::new(-2, 64, 1)).sign = words(15);
            e.set(IVec3::new(-3, 64, 1), r.with(id("black_canvas_sign"), "rotation", "8"));
            e.entity(IVec3::new(-3, 64, 1)).sign = words(0);
            e.set(IVec3::new(2, 66, 1), id("oak_planks"));
            e.set(IVec3::new(2, 65, 1), r.with(id("yellow_hanging_canvas_sign"), "rotation", "8"));
            e.entity(IVec3::new(2, 65, 1)).sign = words(15);
            e.set(IVec3::new(-2, 64, 6), id("cake"));
            e.set(IVec3::new(0, 64, 6), id("apple_pie"));
            e.set(IVec3::new(2, 64, 6), id("rope"));
            e.set(IVec3::new(4, 64, 6), id("tomatoes"));
            e.set(IVec3::new(0, 66, -1), id("glass"));
        });
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
        c.game.player.pos = if low { glam::DVec3::new(-0.5, 64.0, -2.0) } else { glam::DVec3::new(0.5, 67.0, -0.5) };
        c.game.player.old_pos = c.game.player.pos;
        (c.game.player.y_rot, c.game.player.x_rot) = if low { (0.0, 20.0) } else { (0.0, 50.0) };
    }

    /// 森罗厨房：炉灶上的炒锅、汤锅（下了料 / 炖好了）、油壶、搪瓷盆、桌上的菜。
    /// 森罗烧烤：点着的烤架（三根牛肉串翻过两次）、三瓶调料、榨油机（四个油饼）、大缸（六桶菜籽油）、盘里三串、墙上的串谱；快捷栏放调料瓶、串盘。
    fn food_kg_scene(&mut self, view: &str) {
        use glam::IVec3;
        let r = world::blocks::reg();
        let id = |n: &str| r.default_of(n).unwrap_or(world::STONE);
        let st = |n: &str, k: u8| sim::item::Stack::named(n, k);
        let w = &mut WorldEdit(&mut self.streamer, &self.lod);
        let mut tags = (0u32, 0u32, 0u32, 0u32);
        interact::edit(w, &mut self.camera.game.lv, |e| {
            use sim::food::kg;
            let g = IVec3::new(-3, 64, 3);
            e.set(g, r.with(r.with(id("grill"), "lit", "true"), "facing", "north"));
            for i in 0..3 {
                e.entity(g).items.resize(3, None);
                e.entity(g).items[i] = st("raw_beef_skewer", 1);
            }
            e.entity(g).data[0] = 1 | 2 << 8;
            let spice: Vec<_> = ["green_chili_powder", "sichuan_pepper", "onion_powder", "redstone", "gunpowder"].iter().filter_map(|n| r.item(n)).collect();
            let mk = |e: &mut sim::place::Edits, name: &str, n: usize, look: u8, uses: u8| {
                let t = kg::put(e.lv, &kg::Rec { season: spice[..n].to_vec(), look, uses, ..Default::default() });
                st(name, 1).map(|s| sim::item::Stack { tag: t, ..s })
            };
            let b = IVec3::new(-1, 64, 3);
            e.set(b, r.with(r.with(id("seasoning_bottle"), "count", "3"), "facing", "north"));
            e.entity(b).items = vec![mk(e, "empty_seasoning_bottle", 2, 0, 0), mk(e, "pending_seasoning", 4, 0, 0), mk(e, "special_seasoning", 5, 3, 6), None];
            e.set(IVec3::new(1, 64, 3), r.with(r.with(r.with(id("oil_press"), "cake_count", "4"), "press_stage", "2"), "facing", "north"));
            e.entity(IVec3::new(1, 64, 3)).data = [4, 6, 0, 0];
            let v = IVec3::new(3, 64, 3);
            e.set(v, id("big_vat"));
            e.entity(v).data = [6000, 2, 0, 0];
            let p = IVec3::new(5, 64, 3);
            e.set(p, r.with(id("skewer_plate"), "facing", "south"));
            e.entity(p).items = vec![st("grilled_beef_skewer", 1), st("grilled_lamb_skewer", 1), st("grilled_mushroom_skewer", 1), None, None];
            e.set(IVec3::new(-5, 65, 4), id("stone"));
            e.set(IVec3::new(-5, 65, 3), r.with(id("skewer_recipe"), "facing", "north"));
            e.entity(IVec3::new(-5, 65, 3)).items = vec![st("skewer_recipe_book", 1).map(|s| sim::item::Stack { tag: kg::book_tag(&st("raw_beef_skewer", 1).unwrap()), ..s })];
            tags.0 = mk(e, "special_seasoning", 5, 5, 10).map_or(0, |s| s.tag);
            tags.1 = mk(e, "pending_seasoning", 3, 0, 0).map_or(0, |s| s.tag);
            tags.2 = e.lv.pack(vec![st("grilled_beef_skewer", 1), st("grilled_fish_skewer", 1)]);
            tags.3 = kg::oil_tag(40, 1);
            // 高级厨具架：贴着石墙，三格调料、一格只剩过滤、三件厨具挂在钩子上
            e.set(IVec3::new(7, 64, 4), id("stone"));
            e.set(IVec3::new(7, 65, 4), id("stone"));
            let k = IVec3::new(7, 65, 3);
            e.set(k, r.with(id("advanced_rack"), "facing", "north"));
            let oil = st("oil_pot", 1).map(|s| sim::item::Stack { tag: kg::oil_tag(120, 1), ..s });
            let mut items = vec![oil, st("empty_seasoning_bottle", 2), mk(e, "special_seasoning", 4, 2, 3), None, None, st("iron_kitchen_knife", 1), st("kitchen_shovel", 1), st("flint_and_steel", 1), None];
            items.resize(18, None);
            items[9 + 3] = st("pending_seasoning", 1);
            e.entity(k).items = items;
            e.inventory_changed(k);
            // 花椒树、树苗、红绿鱼腥草
            for x in 10..16 {
                for z in 3..9 {
                    e.set(IVec3::new(x, 63, z), id("grass_block"));
                }
            }
            e.pepper_tree(IVec3::new(12, 64, 6));
            e.set(IVec3::new(14, 64, 4), id("pepper_sapling"));
            e.set(IVec3::new(10, 63, 4), id("farmland"));
            e.set(IVec3::new(11, 63, 4), id("farmland"));
            e.set(IVec3::new(10, 64, 4), r.with(id("houttuynia_crop"), "age", "7"));
            e.set(IVec3::new(11, 64, 4), r.with(r.with(id("houttuynia_crop"), "age", "7"), "red_variant", "true"));
        });
        let it = |n: &str, tag: u32| sim::item::Stack::named(n, 1).map(|s| sim::item::Stack { tag, ..s });
        let inv = &mut self.camera.game.inv;
        inv.items[0] = it("special_seasoning", tags.0);
        inv.items[1] = it("pending_seasoning", tags.1);
        inv.items[2] = it("skewer_plate", tags.2);
        inv.items[3] = it("oil_pot", tags.3);
        inv.items[4] = it("skewer_recipe_book", sim::food::kg::book_tag(&sim::item::Stack::named("raw_beef_skewer", 1).unwrap()));
        inv.items[5] = it("raw_beef_skewer", 0);
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
        c.game.player.pos = match view {
            "low" => glam::DVec3::new(0.5, 65.0, 0.5),
            "vat" => glam::DVec3::new(3.5, 65.4, 3.5),
            "board" => glam::DVec3::new(-4.5, 64.5, 1.0),
            "rack" | "rackui" | "rackkey" => glam::DVec3::new(7.5, 64.6, 1.2),
            "plate" => glam::DVec3::new(5.5, 64.2, 1.9),
            "pepper" => glam::DVec3::new(12.5, 65.8, 0.0),
            _ => glam::DVec3::new(0.5, 66.5, 0.0),
        };
        c.game.player.old_pos = c.game.player.pos;
        if view == "rackui" {
            self.home_open = Some(sim::uses::Menu::Device(IVec3::new(7, 65, 3)));
        }
        (c.game.player.y_rot, c.game.player.x_rot) = match view {
            "low" => (0.0, 20.0),
            "vat" => (0.0, 89.0),
            "board" => (0.0, 5.0),
            "rack" | "rackui" | "rackkey" => (0.0, 12.0),
            "plate" => (0.0, 45.0),
            "pepper" => (0.0, 15.0),
            _ => (0.0, 40.0),
        };
    }

    /// 森罗酒馆：开着的酒桶（3 桶葡萄汁、葡萄和糖漂着）、合着的酒桶、压榨桶（半桶葡萄汁、六串葡萄）、地上两瓶酒、一杯鸡尾酒、龙头。
    fn food_kt_scene(&mut self, view: &str) {
        use glam::IVec3;
        let mut tags = 0u32;
        let r = world::blocks::reg();
        let id = |n: &str| r.default_of(n).unwrap_or(world::STONE);
        let st = |n: &str, k: u8| sim::item::Stack::named(n, k);
        let w = &mut WorldEdit(&mut self.streamer, &self.lod);
        interact::edit(w, &mut self.camera.game.lv, |e| {
            let barrel = |e: &mut sim::place::Edits, o: IVec3, open: bool| {
                let b = r.with(id("tavern_barrel"), "facing", "north");
                for y in 0..3 {
                    for row in 0..3 {
                        for col in 0..3 {
                            let s = r.with(r.with(b, "layer", ["floor", "wall", "ceiling"][y as usize]), "index", &(row * 3 + col).to_string());
                            e.set(o + IVec3::new(col - 1, y, row - 1), s);
                        }
                    }
                }
                let be = e.entity(o);
                be.data = [3000, 3, !open as u16, 0];
                be.items = vec![st("grape", 8), st("sugar", 2), None, None, None];
            };
            barrel(e, IVec3::new(-3, 64, 4), true);
            barrel(e, IVec3::new(3, 64, 4), false);
            let t = IVec3::new(0, 64, 2);
            e.set(t, r.with(id("pressing_tub"), "facing", "north"));
            e.entity(t).items = vec![st("grape", 6)];
            e.entity(t).data = [500, 3, 0, 0];
            let d = IVec3::new(-1, 64, 1);
            e.set(d, r.with(r.with(id("wine"), "facing", "south"), "count", "3"));
            e.entity(d).items = vec![st("wine", 1), st("wine", 1).map(|s| sim::item::Stack { damage: 4, ..s }), st("wine", 1), None];
            e.set(IVec3::new(1, 64, 1), r.with(id("mojito"), "facing", "south"));
            e.set(IVec3::new(2, 64, 1), r.with(id("tavern_water_bottle"), "facing", "south"));
            e.set(IVec3::new(3, 65, 2), r.with(id("tap"), "facing", "north"));
            // 雪克杯（两样料）、特调鸡尾酒（红 + 黄 + 蓝的料）、迷之鸡尾酒
            let k = IVec3::new(-1, 64, 0);
            e.set(k, id("shaker"));
            e.entity(k).items = vec![st("mojito", 1), st("wine", 1).map(|s| sim::item::Stack { damage: 5, ..s }), None, None];
            let g = IVec3::new(1, 64, 0);
            e.set(g, r.with(id("signature_cocktail"), "facing", "south"));
            e.entity(g).items = vec![st("wine", 1).map(|s| sim::item::Stack { damage: 5, ..s }), st("rum", 1).map(|s| sim::item::Stack { damage: 6, ..s }), st("vodka", 1).map(|s| sim::item::Stack { damage: 6, ..s })];
            e.set(IVec3::new(0, 64, 0), r.with(id("mystery_cocktail"), "facing", "south"));
            // 葡萄：一根葡萄藤架爬上去往东横着走，下面挂熟的、没熟的葡萄；西边一根冰葡萄、一段打了蜡的空藤架；再往西树叶下挂野葡萄藤
            let vine = |n: &str, t: &str, age: u8| r.with(r.with(id(n), "type", t), "age", &age.to_string());
            for y in 64..66 {
                e.set(IVec3::new(-6, y, 0), vine("grapevine_trellis", "single", 3));
            }
            e.set(IVec3::new(-6, 66, 0), vine("grapevine_trellis", "cross_east_west", 3));
            e.set(IVec3::new(-5, 66, 0), vine("grapevine_trellis", "east_west", 3));
            e.set(IVec3::new(-4, 66, 0), vine("grapevine_trellis", "east_west", 3));
            e.set(IVec3::new(-3, 66, 0), r.with(id("trellis"), "type", "east_west"));
            e.set(IVec3::new(-5, 65, 0), r.with(id("grape_crop"), "age", "5"));
            e.set(IVec3::new(-4, 65, 0), r.with(id("grape_crop"), "age", "2"));
            e.set(IVec3::new(-8, 64, 0), vine("ice_grapevine_trellis", "single", 1));
            e.set(IVec3::new(-8, 65, 0), r.with(r.with(id("trellis"), "type", "single"), "waxed", "true"));
            e.set(IVec3::new(-10, 67, 0), r.with(id("oak_leaves"), "persistent", "true"));
            e.set(IVec3::new(-10, 66, 0), id("wild_grapevine_plant"));
            e.set(IVec3::new(-10, 65, 0), id("wild_grapevine_plant"));
            e.set(IVec3::new(-10, 64, 0), id("wild_grapevine"));
            // 装饰：照玩家的做法放（两格高的、黑板拼大块都要走放置逻辑），人朝南放 → 朝北
            let far = sim::Aabb::at_feet(glam::DVec3::new(0.0, 200.0, 0.0), 0.6, 1.8);
            let put = |e: &mut sim::place::Edits, n: &str, p: IVec3, shift: bool| {
                let u = sim::place::Use { pos: p - IVec3::Y, face: 2, point: glam::DVec3::new(p.x as f64 + 0.5, p.y as f64, p.z as f64 + 0.5), inside: false, yaw: 0.0, pitch: 30.0, shift };
                e.place(r.item(n).unwrap_or(world::STONE), u, &far);
            };
            for x in [-6, -5, -4] {
                put(e, "chalkboard", IVec3::new(x, 64, 8), false);
            }
            put(e, "chalkboard", IVec3::new(-2, 64, 8), true);
            e.write_text(IVec3::new(-5, 64, 8), "今日特饮\n葡萄酒 ×3\n莫吉托 ×1", 1, glam::DVec3::new(-5.0, 64.0, 6.0));
            e.write_text(IVec3::new(-2, 64, 8), "Happy Hour 5-7pm", 0, glam::DVec3::new(-2.0, 64.0, 6.0));
            put(e, "sunflower_sandwich_board", IVec3::new(0, 64, 8), false);
            e.write_text(IVec3::new(0, 64, 8), "WELCOME", 1, glam::DVec3::new(0.0, 64.0, 6.0));
            put(e, "red_bar_stool", IVec3::new(2, 64, 8), false);
            put(e, "blue_bar_stool", IVec3::new(3, 64, 8), false);
            put(e, "white_sofa", IVec3::new(5, 64, 8), false);
            put(e, "white_sofa", IVec3::new(6, 64, 8), false);
            put(e, "stepladder", IVec3::new(8, 64, 8), false);
            put(e, "table", IVec3::new(10, 64, 8), false);
            put(e, "table", IVec3::new(11, 64, 8), false);
            put(e, "bar_counter", IVec3::new(13, 64, 8), false);
            put(e, "bar_counter", IVec3::new(14, 64, 8), false);
            e.set(IVec3::new(0, 68, 6), id("stone"));
            // 吊灯：点石头的底面挂上去
            let u = sim::place::Use { pos: IVec3::new(0, 68, 6), face: 3, point: glam::DVec3::new(0.5, 68.0, 6.5), inside: false, yaw: 0.0, pitch: -30.0, shift: false };
            e.place(r.item("yellow_pendant_lamp").unwrap_or(world::STONE), u, &far);
            for x in [4, 7] {
                e.set(IVec3::new(x, 65, 9), id("stone"));
            }
            let side = |e: &mut sim::place::Edits, n: &str, p: IVec3| {
                let u = sim::place::Use { pos: p + IVec3::Z, face: 5, point: glam::DVec3::new(p.x as f64 + 0.5, p.y as f64 + 0.5, p.z as f64 + 1.0), inside: false, yaw: 0.0, pitch: 0.0, shift: false };
                e.place(r.item(n).unwrap_or(world::STONE), u, &far);
            };
            side(e, "string_lights_red", IVec3::new(4, 65, 8));
            side(e, "ysbb_painting", IVec3::new(7, 65, 8));
            put(e, "sakura_incense", IVec3::new(-8, 64, 8), false);
            let inc = IVec3::new(-8, 64, 8);
            let s = e.get(inc);
            e.set(inc, r.with(s, "open", "true"));
            // 酒架：瓶托（一瓶）、斜架、圆架、地窖柜、吧台柜、杯架
            put(e, "holder", IVec3::new(-6, 64, 11), false);
            put(e, "tilted_rack", IVec3::new(-4, 64, 11), false);
            put(e, "circular_rack", IVec3::new(-2, 64, 11), false);
            put(e, "cellar_cabinet", IVec3::new(0, 64, 11), false);
            put(e, "bar_cabinet", IVec3::new(2, 64, 11), false);
            put(e, "glassware_holder", IVec3::new(4, 64, 11), false);
            for (p, n) in [((-6, 11), 1), ((-4, 11), 3), ((-2, 11), 6), ((0, 11), 9), ((2, 11), 2), ((4, 11), 4)] {
                let q = IVec3::new(p.0, 64, p.1);
                let b = if p.0 == 4 { "empty_glassware" } else if p.0 == 2 { "rum" } else { "wine" };
                let k = e.entity(q).items.len().min(n);
                for i in 0..k {
                    e.entity(q).items[i] = st(b, 1);
                }
            }
            tags = e.lv.pack(vec![st("wine", 1).map(|s| sim::item::Stack { damage: 5, ..s }), st("rum", 1).map(|s| sim::item::Stack { damage: 6, ..s }), st("vodka", 1).map(|s| sim::item::Stack { damage: 6, ..s }), st("signature_cocktail", 1)]);
        });
        let inv = &mut self.camera.game.inv;
        inv.items[3] = sim::item::Stack::named("shaker", 1).map(|s| sim::item::Stack { tag: tags, ..s });
        inv.items[4] = sim::item::Stack::named("signature_cocktail", 1).map(|s| sim::item::Stack { tag: tags, ..s });
        inv.items[0] = sim::item::Stack::named("wine", 1).map(|s| sim::item::Stack { damage: 5, ..s });
        inv.items[1] = sim::item::Stack::named("mojito", 1);
        inv.items[2] = sim::item::Stack::named("grape_bucket", 1);
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
        // 视角可以直接写 x,y,z,偏航,俯仰
        // 写字界面：打开大黑板的
        if view == "text" {
            self.home_open = Some(sim::uses::Menu::Text(IVec3::new(-5, 64, 8)));
        }
        let v: Vec<f64> = view.split(',').filter_map(|t| t.parse().ok()).collect();
        let v = if v.len() == 5 { v } else if view == "text" { vec![-4.5, 64.0, 6.5, 0.0, 10.0] } else { vec![0.0, 66.0, -3.0, 0.0, 25.0] };
        // 测试时会落地：脚下垫一块玻璃
        let under = glam::DVec3::new(v[0], v[1] - 0.5, v[2]).floor().as_ivec3();
        interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut self.camera.game.lv, |e| e.set(under, id("glass")));
        let c = &mut self.camera;
        c.game.player.pos = glam::DVec3::new(v[0], v[1], v[2]);
        c.game.player.old_pos = c.game.player.pos;
        (c.game.player.y_rot, c.game.player.x_rot) = (v[3] as f32, v[4] as f32);
    }

    /// 屠宰工艺：肉钩挂牛、屠宰台摆牛肉、绞肉机、动物头（地上 / 墙上）、兽皮地毯、标本、盔甲架穿衣服。
    fn food_bc_scene(&mut self, view: &str) {
        use glam::IVec3;
        const Y: i32 = 120;
        let r = world::blocks::reg();
        let id = |n: &str| r.default_of(n).unwrap_or(world::STONE);
        let st = |n: &str, k: u8| sim::item::Stack::named(n, k);
        let w = &mut WorldEdit(&mut self.streamer, &self.lod);
        interact::edit(w, &mut self.camera.game.lv, |e| {
            let far = sim::Aabb::at_feet(glam::DVec3::new(0.0, 200.0, 0.0), 0.6, 1.8);
            let put = |e: &mut sim::place::Edits, n: &str, p: IVec3| {
                let u = sim::place::Use { pos: p - IVec3::Y, face: 2, point: glam::DVec3::new(p.x as f64 + 0.5, p.y as f64, p.z as f64 + 0.5), inside: false, yaw: 0.0, pitch: 30.0, shift: false };
                e.place(r.item(n).unwrap_or(world::STONE), u, &far);
            };
            // 场景悬在空中：铺一块石台
            for x in -9..=9 {
                for z in -3..=9 {
                    e.set(IVec3::new(x, Y - 1, z), id("smooth_stone"));
                }
            }
            // 肉钩：挂在石头下面，挂一头牛（第 0 步：放血，桶晃着）
            let h = IVec3::new(-3, Y + 3, 4);
            e.set(h + IVec3::Y, id("stone"));
            let hook = r.with(r.with(id("meat_hook"), "facing", "north"), "waterlogged", "false");
            e.set(h, hook);
            e.set(h - IVec3::Y, r.with(hook, "dummy", "1"));
            e.set(h - IVec3::Y * 2, r.with(hook, "dummy", "2"));
            e.entity(h).items = vec![st("cow_carcass", 1)];
            // 屠宰台摆牛肉（拿屠宰刀那步）
            put(e, "butcher_block_block_item", IVec3::new(0, Y, 4));
            let b = IVec3::new(0, Y, 4);
            e.entity(b).items = vec![st("beef", 1)];
            e.set(b + IVec3::Y, r.with(e.get(b), "dummy", "true"));
            // 绞肉机：碎牛肉 4 块 + 绞肉刀头，摇了 2 下
            put(e, "grinder_block_item", IVec3::new(2, Y, 4));
            let g = IVec3::new(2, Y, 4);
            e.entity(g).items = vec![st("beef_scraps", 4), st("grinder_tip", 1), None];
            e.entity(g).data = [2, 4, 1, 0];
            e.entity(g).total[0] = 1;
            // 动物头：地上的牛头（转 45°）、墙上的猪头、羊头骨
            e.set(IVec3::new(4, Y, 4), r.with(id("cow_head"), "rotation", "2"));
            e.set(IVec3::new(5, Y, 4), id("sheep_skull_head"));
            e.set(IVec3::new(6, Y + 1, 5), id("stone"));
            e.set(IVec3::new(6, Y + 1, 4), r.with(id("pig_head_wall"), "facing", "north"));
            e.set(IVec3::new(7, Y, 4), id("rabbit_gold_head"));
            put(e, "cow_hide", IVec3::new(-5, Y, 3));
            put(e, "taxidermy_cow_item_block", IVec3::new(-7, Y, 5));
            // 盔甲架：牛头套、手套、围裙
            if e.put_stand(IVec3::new(-1, Y, 7), 0.0)
                && let Some(s) = e.lv.stands.last_mut()
            {
                s.gear[sim::things::HEAD] = st("cow_hood", 1);
                s.gear[sim::things::CHEST] = st("gloves", 1);
                s.gear[sim::things::LEGS] = st("apron", 1);
            }
            if e.put_stand(IVec3::new(1, Y, 7), 0.0)
                && let Some(s) = e.lv.stands.last_mut()
            {
                s.gear[sim::things::HEAD] = st("white_bunny_ears", 1);
                s.gear[sim::things::LEGS] = st("white_bunny_tail", 1);
            }
        });
        let c = &mut self.camera;
        c.game.inv.items[0] = sim::item::Stack::named("butcher_knife", 1);
        c.game.inv.armor[3] = sim::item::Stack::named("pig_hood", 1);
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
        let v: Vec<f64> = view.split(',').filter_map(|t| t.parse().ok()).collect();
        let v = if v.len() == 5 { v } else { vec![0.5, Y as f64, -1.0, 0.0, 15.0] };
        let under = glam::DVec3::new(v[0], v[1] - 0.5, v[2]).floor().as_ivec3();
        interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut self.camera.game.lv, |e| e.set(under, id("glass")));
        let c = &mut self.camera;
        c.game.player.pos = glam::DVec3::new(v[0], v[1], v[2]);
        c.game.player.old_pos = c.game.player.pos;
        (c.game.player.y_rot, c.game.player.x_rot) = (v[3] as f32, v[4] as f32);
    }

    fn tech_scene(&mut self, view: &str) {
        use glam::IVec3;
        const Y: i32 = 120;
        let r = world::blocks::reg();
        let w = &mut WorldEdit(&mut self.streamer, &self.lod);
        let mut oven = None;
        let mut furnaces = Vec::new();
        let mut squeezers = Vec::new();
        let mut cl = None;
        let mut radio = None;
        let mut ctable = None;
        let mut cloche = None;
        let mut mif = None;
        let mut shelf = None;
        let mut ie_crate = None;
        let mut first: std::collections::HashMap<&str, IVec3> = Default::default();
        interact::edit(w, &mut self.camera.game.lv, |e| {
            for x in -14..=14 {
                for z in -3..=28 {
                    e.set(IVec3::new(x, Y - 1, z), r.default_of("smooth_stone").unwrap());
                }
            }
            let row = [
                "connector_lv", "capacitor_lv", "cagelamp", "conveyor_basic", "sheetmetal_steel", "storage_steel", "metal_barrel", "treated_wood_horizontal",
                "osmium_ore", "solar_generator", "ultimate_energy_cube", "ultimate_universal_cable", "ultimate_mechanical_pipe", "ultimate_fluid_tank",
                "system_computer",
            ];
            for (k, n) in row.iter().enumerate() {
                let Some(id) = r.default_of(n) else {
                    eprintln!("科技场景：没有 {n}");
                    continue;
                };
                let id = r.with(id, "facing", "north");
                e.set(IVec3::new(k as i32 - 9, Y, 2), id);
            }
            // 多方块：照模板摆好，再用工程师锤点触发方块成形（和玩家一样走 sim）。柴油机镜像，焦炉朝东
            use sim::tech::multiblock::{find, layout};
            for (name, at, mirror, q) in [("crusher", IVec3::new(-10, Y, 8), false, 0), ("coke_oven", IVec3::new(-2, Y, 9), false, 1), ("diesel_generator", IVec3::new(5, Y, 7), true, 0), ("ie_blast_furnace", IVec3::new(-11, Y, 13), false, 0), ("advanced_blast_furnace", IVec3::new(-5, Y, 13), false, 0), ("alloy_smelter", IVec3::new(1, Y, 13), false, 0), ("metal_press", IVec3::new(8, Y, 13), false, 0), ("squeezer", IVec3::new(12, Y, 9), false, 0), ("fermenter", IVec3::new(12, Y, 5), false, 0), ("refinery", IVec3::new(-14, Y, 3), false, 0), ("mixer", IVec3::new(-14, Y, -3), false, 0), ("arc_furnace", IVec3::new(-2, Y, 18), false, 0), ("assembler", IVec3::new(6, Y, 18), false, 0), ("auto_workbench", IVec3::new(2, Y, 24), false, 0), ("silo", IVec3::new(-12, Y, 22), false, 0), ("tank", IVec3::new(-7, Y, 22), false, 0), ("chunk_loader", IVec3::new(7, Y, 25), false, 0), ("ie_lightning_rod", IVec3::new(12, Y, 25), false, 0), ("radio_tower", IVec3::new(-4, Y, 26), false, 0), ("shelf", IVec3::new(-12, Y, 28), false, 0), ("sawmill", IVec3::new(-10, Y, 36), false, 0), ("bottling_machine", IVec3::new(0, Y, 36), false, 0)] {
                let Some(t) = find(name) else {
                    eprintln!("科技场景：没有多方块 {name}");
                    continue;
                };
                let (cells, trig) = layout(t, at, mirror, q);
                if let Some(c) = cells.first() {
                    first.insert(name, c.0);
                }
                for (p, s) in cells {
                    e.set(p, s);
                }
                // 点的那面 = 朝向的反面
                let face = [4usize, 1, 5, 0][q as usize];
                let u = sim::place::Use { pos: trig, face, point: trig.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
                if !e.ie_hammer(&u) {
                    eprintln!("科技场景：{name} 没成形");
                }
            }
            // 电线：创造电容 → 低压接线器 ～铜线～ 变压器 ～琥珀金线～ 中压接线器 → 中压电容；旁边断路开关、电流表、杆式变压器、结构绳
            use sim::tech::wire::Wire;
            let at = |x: i32, y: i32, z: i32| IVec3::new(x, Y + y, z);
            let st = |n: &str, props: &[(&str, &str)]| props.iter().fold(r.default_of(n).unwrap(), |s, (k, v)| r.with(s, k, v));
            e.set(at(-8, 0, 0), st("capacitor_creative", &[]));
            e.set(at(-8, 1, 0), st("connector_lv", &[("facing", "down")]));
            e.set(at(-2, 0, 0), st("transformer", &[("facing", "north")]));
            e.ie_placed(at(-2, 0, 0), st("transformer", &[("facing", "north")]));
            e.set(at(5, 0, 0), st("capacitor_mv", &[("up", "in")]));
            e.set(at(5, 1, 0), st("connector_mv", &[("facing", "down")]));
            let top = glam::DVec3::new(0.5, 1.0, 0.5);
            for (w, a, b) in [
                (Wire::Copper, (at(-8, 1, 0), top), (at(-2, 2, 0), glam::DVec3::new(0.2, 1.0, 0.5))),
                (Wire::Electrum, (at(-2, 2, 0), glam::DVec3::new(0.8, 1.0, 0.5)), (at(5, 1, 0), top)),
            ] {
                if let Some(why) = e.ie_connect(w, a, b) {
                    eprintln!("科技场景：{w:?} 没接上：{why}");
                }
            }
            e.set(at(10, 0, 2), st("treated_post", &[]));
            e.set(at(10, 2, 2), st("connector_structural", &[("facing", "down")]));
            e.set(at(-12, 2, 2), st("connector_structural", &[("facing", "down")]));
            e.set(at(-12, 0, 2), st("treated_post", &[]));
            if let Some(why) = e.ie_connect(Wire::Rope, (at(-12, 2, 2), top), (at(10, 2, 2), top)) {
                eprintln!("科技场景：绳子没接上：{why}");
            }
            e.set(at(1, 0, -1), st("breaker_switch", &[("facing", "down"), ("rotation", "1")]));
            e.set(at(3, 0, -1), st("capacitor_lv", &[("north", "out"), ("east", "in")]));
            e.set(at(-5, 0, -1), st("current_transformer", &[("facing", "north")]));
            e.ie_placed(at(-5, 0, -1), st("current_transformer", &[("facing", "north")]));
            e.set(at(12, 0, -1), st("connector_redstone", &[("facing", "down"), ("io", "out"), ("channel", "red")]));
            e.set(at(13, 0, -1), st("connector_probe", &[("facing", "down"), ("tx", "lime")]));
            e.tech(at(13, 0, -1)).v[3] = 6;
            // 状态单元（置位红、复位蓝、输出橙）、计时器（2 秒、要控制信号、控制频道黄绿）
            e.set(at(14, 0, -1), st("redstone_state_cell", &[("facing", "down"), ("channel", "orange")]));
            (e.tech(at(14, 0, -1)).v[2], e.tech(at(14, 0, -1)).v[3]) = (14, 11);
            e.set(at(15, 0, -1), st("redstone_timer", &[("facing", "down"), ("channel", "red")]));
            let tv = &mut e.tech(at(15, 0, -1)).v;
            (tv[2], tv[4], tv[7]) = (40, 1, 5);
            // 警报器（朝上、喇叭声）、配线盘（白 → 橙反相、红 → 蓝）
            e.set(at(16, 0, -1), st("siren", &[("facing", "up")]));
            e.tech(at(16, 0, -1)).v[3] = 1;
            e.set(at(17, 0, -1), st("redstone_switchboard", &[("facing", "north")]));
            e.ie_switchboard(at(17, 0, -1), 1, Some((0, true)));
            e.ie_switchboard(at(17, 0, -1), 11, Some((14, false)));
            e.set(at(18, 0, -1), st("siren", &[("facing", "north")]));
            // 逻辑单元（两块板：R0 = 白，橙 = NOT R0）、电路台（料、电都给够，改写格放一块 AND 板）
            {
                use sim::tech::logic::{Instr, circuit_board};
                let q = at(20, 0, -1);
                e.set(q, st("logic_unit", &[]));
                let be = e.entity(q);
                be.items = vec![None; sim::tech::logic::UNIT_SLOTS];
                be.items[0] = Instr::new(0, 16, &[0]).and_then(|i| circuit_board(&i, ""));
                be.items[3] = Instr::new(1, 1, &[16]).and_then(|i| circuit_board(&i, "反相"));
                e.logic_changed(q);
                let q = at(22, 0, -1);
                let s = st("circuit_table", &[("facing", "north")]);
                e.set(q, s);
                e.ie_placed(q, s);
                let be = e.entity(q);
                be.items = vec![sim::item::Stack::named("circuit_board", 6), sim::item::Stack::named("electron_tube", 12), sim::item::Stack::named("wire_copper", 20), Instr::new(3, 1, &[0, 14]).and_then(|i| circuit_board(&i, "与门")), None];
                e.tech(q).energy = sim::tech::logic::TABLE_ENERGY;
                ctable = Some(q);
            }
            // 气球：四只不同染法（第二只换花样），头两只用麻绳连上，第一只拴在下面的结构接线器上
            for (i, (style, c0, c1)) in [(0, 15, 12), (1, 15, 12), (0, 5, 0), (1, 2, 16)].into_iter().enumerate() {
                let q = at(36 + 2 * i as i32, 3, -1);
                e.set(q, st("balloon", &[]));
                let t = e.tech(q);
                (t.v[0], t.v[1], t.v[2]) = (style, c0, c1);
            }
            e.set(at(36, 0, -1), st("connector_structural", &[("facing", "down")]));
            for (a, b) in [((at(36, 3, -1), top), (at(38, 3, -1), top)), ((at(36, 3, -1), top), (at(36, 0, -1), top))] {
                if let Some(why) = e.ie_connect(Wire::Rope, a, b) {
                    eprintln!("科技场景：气球绳子没接上：{why}");
                }
            }
            // 刀片刺网：地上一排三个（两头有墙）、中间叠一个；旁边单独一个
            for x in 43..=49 {
                e.set(at(x, -1, -1), r.default_of("smooth_stone").unwrap());
            }
            for q in [at(44, 0, -1), at(45, 0, -1), at(46, 0, -1), at(45, 1, -1), at(48, 0, -1)] {
                let s = st("razor_wire", &[("facing", "north")]);
                e.put_placed(q, s);
            }
            // 条帘：靠墙两个（白、红），挂横梁底下三个（白、蓝、黄绿）
            for x in 51..=58 {
                e.set(at(x, -1, -1), r.default_of("smooth_stone").unwrap());
                for y in 0..4 {
                    e.set(at(x, y, -2), r.default_of("stone_bricks").unwrap());
                }
            }
            for x in 55..=57 {
                e.set(at(x, 3, -1), r.default_of("stone_bricks").unwrap());
            }
            let dyed = |d: &str| sim::tech::curtain::craft(&[sim::item::Stack::named("strip_curtain", 1).unwrap(), sim::item::Stack::named(d, 1).unwrap()]).unwrap();
            for (q, ceil, item) in [
                (at(52, 2, -1), false, sim::item::Stack::named("strip_curtain", 1).unwrap()),
                (at(53, 2, -1), false, dyed("red_dye")),
                (at(55, 2, -1), true, sim::item::Stack::named("strip_curtain", 1).unwrap()),
                (at(56, 2, -1), true, dyed("blue_dye")),
                (at(57, 2, -1), true, dyed("lime_dye")),
            ] {
                let s = st("strip_curtain", &[("facing", "north"), ("ceiling_attached", if ceil { "true" } else { "false" })]);
                e.set(q, s);
                e.unpack(q, item);
            }
            // 工具箱（放下的，里面有东西）、电磁铁
            {
                let q = at(60, 0, -1);
                e.set(at(60, -1, -1), r.default_of("smooth_stone").unwrap());
                e.set(at(62, -1, -1), r.default_of("smooth_stone").unwrap());
                let s = st("toolbox_block", &[("facing", "south")]);
                e.set(q, s);
                let be = e.entity(q);
                be.items = vec![None; sim::tech::toolbox::SLOTS];
                be.items[0] = sim::item::Stack::named("bread", 5);
                be.items[3] = sim::item::Stack::named("hammer", 1);
                be.items[10] = sim::item::Stack::named("wirecoil_copper", 8);
                be.items[16] = sim::item::Stack::named("stone", 32);
                e.set(at(62, 0, -1), st("electromagnet", &[("facing", "south")]));
                // 沉浸工程工作台：合成格摆着两根原木、存的格子里放点东西
                e.set(at(64, -1, -1), r.default_of("smooth_stone").unwrap());
                let q = at(64, 0, -1);
                e.set(q, st("craftingtable", &[("facing", "south")]));
                let be = e.entity(q);
                be.items = vec![None; sim::tech::craftingtable::SLOTS];
                be.items[sim::tech::craftingtable::GRID0 + 4] = sim::item::Stack::named("oak_log", 2);
                be.items[0] = sim::item::Stack::named("iron_ingot", 12);
                e.craft_table_update(q);
            }
            // 蓝图架：朝南，放了 0、4、5、8 四格
            {
                e.set(at(72, -1, -1), r.default_of("smooth_stone").unwrap());
                let q = at(72, 0, -1);
                let mut id = st("blueprint_shelf", &[("facing", "south")]);
                for i in [0, 4, 5, 8] {
                    id = r.with(id, &format!("blueprint_{i}"), "true");
                }
                e.set(q, id);
                let be = e.entity(q);
                be.items = vec![None; sim::tech::bpshelf::SLOTS];
                for i in [0, 4, 5, 8] {
                    be.items[i] = sim::item::Stack::named("blueprint", 1);
                }
            }
            // 穿墙接线器：低压穿石砖、高压穿木板、红石穿玻璃；两头各接一根线到地上的接线器
            for (y, conn, wall, wire, far) in [(1, "connector_lv", "stone_bricks", Wire::Copper, "connector_lv"), (2, "connector_hv", "oak_planks", Wire::Steel, "connector_hv"), (3, "connector_redstone", "glass", Wire::Redstone, "connector_redstone")] {
                e.set(at(67, y, -1), st(conn, &[("facing", "east")]));
                e.set(at(68, y, -1), r.default_of(wall).unwrap());
                e.set(at(69, y, -1), st(conn, &[("facing", "west")]));
                for x in [66, 70] {
                    e.set(at(x, -1, y - 2), r.default_of("smooth_stone").unwrap());
                    e.set(at(x, 0, y - 2), st(far, &[("facing", "down")]));
                }
                let top = glam::DVec3::new(0.5, 1.0, 0.5);
                for (a, b) in [(at(66, 0, y - 2), at(67, y, -1)), (at(69, y, -1), at(70, 0, y - 2))] {
                    if let Some(why) = e.ie_connect(wire, (a, top), (b, top)) {
                        eprintln!("科技场景：穿墙线没接上：{why}");
                    }
                }
                if !e.feedthrough_form(at(67, y, -1)) {
                    eprintln!("科技场景：穿墙接线器没成形 {y}");
                }
            }
            // 钟罩：小麦、南瓜、甘蔗、工业大麻、丁香各长到一部分；最后一个空的
            for (i, crop) in [Some(("wheat_seeds", "dirt", 0.7)), Some(("pumpkin_seeds", "dirt", 0.8)), Some(("sugar_cane", "sand", 0.5)), Some(("seed", "dirt", 0.9)), Some(("lilac", "dirt", 0.6)), None].into_iter().enumerate() {
                let q = at(24 + 2 * i as i32, 0, -1);
                let s = st("cloche", &[("facing", "north")]);
                e.set(q, s);
                e.ie_placed(q, s);
                let Some((seed, soil, g)) = crop else { continue };
                let be = e.entity(q);
                be.items = vec![None; sim::tech::cloche::SLOTS];
                be.items[0] = sim::item::Stack::named(soil, 1);
                be.items[1] = sim::item::Stack::named(seed, 1);
                be.items[2] = sim::item::Stack::named("bone_meal", 8);
                let (soil, seed) = (be.items[0], be.items[1]);
                let t = e.tech(q);
                t.energy = sim::tech::cloche::ENERGY;
                t.tanks = vec![sim::tech::fluid::Tank { fluid: sim::tech::fluid::water(), amount: 3000 }];
                let fs = sim::tech::fluid::Fs { fluid: sim::tech::fluid::water(), amount: 3000, press: false };
                let time = sim::tech::cloche::find(seed, soil, fs).map_or(1, |r| r.time);
                t.v[0] = (g * time as f32).to_bits() as i32;
                t.v[1] = 3000;
                if i == 0 {
                    cloche = Some(q);
                }
            }
            // 焦炉里放上煤、烧到一半、罐里一些杂酚油（看界面用）
            let c = IVec3::new(-2, Y, 9);
            if let Some((m, _)) = e.mb_master(c, e.get(c)) {
                let be = e.entity(m);
                be.items = vec![sim::item::Stack::named("coal", 12), sim::item::Stack::named("coal_coke", 3), sim::item::Stack::named("bucket", 1), None];
                let t = be.tech.get_or_insert_with(Default::default);
                t.tanks = vec![sim::tech::fluid::Tank { fluid: sim::tech::fluid::fluid("immersiveengineering:creosote"), amount: 5000 }];
                t.v[0] = 1800;
                t.v[1] = 900;
                oven = Some(m);
            }
            // 高炉、改良高炉（两边预热器满电）、合金窑：放上料和燃料，开始烧
            let st2 = |n: &str, k: u8| sim::item::Stack::named(n, k);
            for (c, items) in [
                (IVec3::new(-11, Y, 13), [st2("iron_ingot", 8), st2("coal_coke", 4), None, None]),
                (IVec3::new(-5, Y, 13), [st2("iron_ingot", 8), st2("coal_coke", 4), None, None]),
                (IVec3::new(1, Y, 13), [st2("copper_ingot", 8), st2("ingot_nickel", 8), st2("coal", 4), None]),
            ] {
                if let Some((m, _)) = e.mb_master(c, e.get(c)) {
                    e.entity(m).items = items.to_vec();
                    furnaces.push(m);
                }
            }
            // 榨汁机、发酵机：放料、通电、罐里一些油
            for (c, input, f) in [(IVec3::new(12, Y, 9), "wheat_seeds", "immersiveengineering:plantoil"), (IVec3::new(12, Y, 5), "apple", "immersiveengineering:ethanol")] {
                if let Some((m, _)) = e.mb_master(c, e.get(c)) {
                    let be = e.entity(m);
                    be.items = vec![None; 11];
                    be.items[0] = sim::item::Stack::named(input, 32);
                    be.items[1] = sim::item::Stack::named(input, 16);
                    be.items[9] = sim::item::Stack::named("bucket", 1);
                    let t = be.tech.get_or_insert_with(Default::default);
                    t.energy = 12000;
                    t.tanks = vec![sim::tech::fluid::Tank { fluid: sim::tech::fluid::fluid(f), amount: 9000 }];
                    squeezers.push(m);
                }
            }
            // 机器接口：贴着榨汁机的红石口，两条设置（物品输入 → 橙、电量 50% → 红）
            if let Some(&sq) = squeezers.first() {
                let sid = e.get(sq);
                if let Some(port) = e.mb_abs(sq, sid, IVec3::new(2, 1, 2)) {
                    for d in [sim::place::N, sim::place::S, sim::place::E, sim::place::W] {
                        let q = port + sim::place::vec(d);
                        if e.get(q) == world::AIR {
                            let f = ["east", "west", "up", "down", "south", "north"][world::blocks::opposite(d)];
                            e.set(q, st("machine_interface", &[("facing", f)]));
                            e.mif_config(q, 0, Some(sim::tech::mif::Config { check: 1, option: 0, color: 1 }));
                            e.mif_config(q, 1, Some(sim::tech::mif::Config { check: 4, option: 3, color: 14 }));
                            e.mif_input_color(q, 4);
                            mif = Some(q);
                            break;
                        }
                    }
                }
            }
            // 精炼厂：两罐原料、硝石粉、通电
            if let Some((m, _)) = e.mb_master(IVec3::new(-14, Y, 3), e.get(IVec3::new(-14, Y, 3))) {
                use sim::tech::fluid::{Tank, fluid};
                let be = e.entity(m);
                be.items = vec![sim::item::Stack::named("dust_saltpeter", 4), sim::item::Stack::named("bucket", 1), None];
                let t = be.tech.get_or_insert_with(Default::default);
                t.energy = 16000;
                t.tanks = vec![Tank { fluid: fluid("immersiveengineering:plantoil"), amount: 12000 }, Tank { fluid: fluid("immersiveengineering:ethanol"), amount: 6000 }, Tank::default()];
                squeezers.push(m);
            }
            // 搅拌机：水 + 酒精，红石粉、硫粉、铜粉
            if let Some((m, _)) = e.mb_master(IVec3::new(-14, Y, -3), e.get(IVec3::new(-14, Y, -3))) {
                use sim::tech::fluid::{Tank, fluid};
                let be = e.entity(m);
                be.items = vec![None; 8];
                be.items[0] = sim::item::Stack::named("redstone", 16);
                be.items[3] = sim::item::Stack::named("dust_sulfur", 8);
                be.items[4] = sim::item::Stack::named("dust_copper", 8);
                let t = be.tech.get_or_insert_with(Default::default);
                t.energy = 16000;
                t.tanks = vec![Tank { fluid: fluid("immersiveengineering:ethanol"), amount: 2000 }, Tank { fluid: fluid("minecraft:water"), amount: 3000 }];
                squeezers.push(m);
            }
            // 电弧炉：铁锭 + 焦炭粉、铁矿、三根电极、通电
            if let Some((m, _)) = e.mb_master(IVec3::new(-2, Y, 18), e.get(IVec3::new(-2, Y, 18))) {
                let be = e.entity(m);
                be.items = vec![None; 26];
                be.items[0] = sim::item::Stack::named("iron_ingot", 16);
                be.items[1] = sim::item::Stack::named("iron_ingot", 16);
                be.items[2] = sim::item::Stack::named("raw_iron", 8);
                be.items[12] = sim::item::Stack::named("dust_coke", 16);
                for i in 23..26 {
                    be.items[i] = sim::item::Stack::named("graphite_electrode", 1);
                }
                be.tech.get_or_insert_with(Default::default).energy = 64000;
                squeezers.push(m);
            }
            // 装配机：原木 → 木板 → 木棍，罐里一些水
            if let Some((m, _)) = e.mb_master(IVec3::new(6, Y, 18), e.get(IVec3::new(6, Y, 18))) {
                let be = e.entity(m);
                be.items = vec![None; 48];
                be.items[0] = sim::item::Stack::named("oak_log", 16);
                be.items[21] = sim::item::Stack::named("oak_log", 1);
                be.items[30] = sim::item::Stack::named("oak_planks", 1);
                be.items[33] = sim::item::Stack::named("oak_planks", 1);
                be.items[39] = sim::item::Stack::named("iron_ingot", 1);
                be.items[41] = sim::item::Stack::named("iron_ingot", 1);
                be.items[43] = sim::item::Stack::named("iron_ingot", 1);
                let t = be.tech.get_or_insert_with(Default::default);
                t.energy = 20000;
                t.tanks = vec![sim::tech::fluid::Tank { fluid: sim::tech::fluid::fluid("minecraft:water"), amount: 5000 }, Default::default(), Default::default()];
                squeezers.push(m);
            }
            // 自动工作台：零件蓝图选铁零件，料够做几份，通电
            if let Some((m, _)) = e.mb_master(IVec3::new(2, Y, 24), e.get(IVec3::new(2, Y, 24))) {
                let be = e.entity(m);
                be.items = vec![None; 17];
                be.items[0] = sim::tech::workbench::blueprint("components");
                be.items[1] = sim::item::Stack::named("plate_iron", 16);
                be.items[2] = sim::item::Stack::named("copper_ingot", 8);
                e.tech(m).energy = 32000;
                let iron = sim::tech::workbench::recipes("components").iter().position(|&r| sim::tech::workbench::BLUEPRINT[r].out.name() == "component_iron").unwrap_or(0);
                e.auto_workbench_select(m, iron);
                squeezers.push(m);
            }
            // 机器动画（截图看）：粉碎机、金属压床、锯木机、灌装机各塞几条走到一半的加工，通电
            {
                use sim::tech::process::Proc;
                let st2 = |n: &str| sim::item::Stack::named(n, 1).unwrap();
                // 截图前要跑 60 刻：不通电，加工停在给的那一步
                let put = |e: &mut sim::place::Edits, c: IVec3, items: Vec<Option<sim::item::Stack>>, procs: Vec<Proc>| {
                    if let Some((m, _)) = e.mb_master(c, e.get(c)) {
                        if !items.is_empty() {
                            e.entity(m).items = items;
                        }
                        e.tech(m).procs = procs;
                    }
                };
                let at = |r: i32, it: &str, tick: i32| Proc { tick, ..Proc::in_world(r, vec![st2(it)]) };
                put(e, IVec3::new(-10, Y, 8), vec![], vec![at(0, "iron_ore", 40)]);
                put(e, IVec3::new(8, Y, 13), vec![Some(st2("mold_plate"))], vec![at(0, "iron_ingot", 10), at(0, "iron_ingot", 61)]);
                put(e, IVec3::new(-10, Y, 36), vec![Some(st2("sawblade"))], vec![at(0, "oak_log", 30), at(0, "oak_log", 60)]);
                put(e, IVec3::new(0, Y, 36), vec![], vec![at(0, "glass_bottle", 20), at(0, "glass_bottle", 32)]);
                if let Some((m, _)) = e.mb_master(IVec3::new(0, Y, 36), e.get(IVec3::new(0, Y, 36))) {
                    e.tech(m).tanks = vec![sim::tech::fluid::Tank { fluid: sim::tech::fluid::fluid("minecraft:water"), amount: 6000 }];
                }
                // 电弧炉倒钢水、柴油机在转（只看样子）
                if let Some((m, _)) = e.mb_master(IVec3::new(-2, Y, 18), e.get(IVec3::new(-2, Y, 18))) {
                    e.tech(m).v[1] = 20;
                }
            }
            // 筒仓装 500 煤、储罐装 300 桶水
            if let Some((m, _)) = e.mb_master(IVec3::new(-12, Y, 22), e.get(IVec3::new(-12, Y, 22))) {
                e.silo_insert(m, sim::item::Stack::named("coal", 64).unwrap());
                e.tech(m).v[0] = 500;
            }
            if let Some((m, _)) = e.mb_master(IVec3::new(-7, Y, 22), e.get(IVec3::new(-7, Y, 22))) {
                e.tech(m).tanks = vec![sim::tech::fluid::Tank { fluid: sim::tech::fluid::fluid("minecraft:water"), amount: 300000 }];
            }
            // 区块加载器：3 张纸、满电
            if let Some((m, _)) = e.mb_master(IVec3::new(7, Y, 25), e.get(IVec3::new(7, Y, 25))) {
                e.entity(m).items = vec![sim::item::Stack::named("paper", 3)];
                e.tech(m).energy = 32000;
                cl = Some(m);
            }
            // 无线电塔：满电
            if let Some(&c) = first.get("radio_tower")
                && let Some((m, _)) = e.mb_master(c, e.get(c))
            {
                e.tech(m).energy = 64000;
                radio = Some(m);
            } else {
                eprintln!("科技场景：无线电塔找不到主方块 {:?}", first.get("radio_tower"));
            }
            // 货架：几种箱子，第一个箱子里装点东西；旁边一个木箱
            if let Some(&c) = first.get("shelf")
                && let Some((m, _)) = e.mb_master(c, e.get(c))
            {
                let tag = e.lv.pack(vec![sim::item::Stack::named("iron_ingot", 32), None, sim::item::Stack::named("coal", 16)]);
                let mut items = vec![None; 24];
                for (i, n) in [(0, "crate"), (1, "reinforced_crate"), (2, "shulker_box"), (5, "red_shulker_box"), (6, "crate"), (8, "crate"), (9, "lime_shulker_box"), (13, "reinforced_crate"), (16, "blue_shulker_box"), (22, "crate")] {
                    items[i] = sim::item::Stack::named(n, 1);
                }
                if let Some(s) = &mut items[0] {
                    s.tag = tag;
                }
                e.entity(m).items = items;
                let id = e.get(m);
                shelf = e.mb_abs(m, id, IVec3::new(0, 1, 0));
            }
            {
                let q = IVec3::new(-7, Y, 29);
                e.set(q, r.default_of("crate").unwrap());
                let be = e.entity(q);
                be.items = vec![None; 27];
                be.items[0] = sim::item::Stack::named("iron_ingot", 20);
                be.items[10] = sim::item::Stack::named("treated_wood_horizontal", 64);
                ie_crate = Some(q);
            }
            // 工程师工作台：零件蓝图 + 铁板、铜锭
            {
                let q = IVec3::new(11, Y, 19);
                let s = st("ie_workbench", &[("facing", "north")]);
                e.set(q, s);
                e.ie_placed(q, s);
                let be = e.entity(q);
                be.items = vec![None; sim::tech::workbench::slots()];
                be.items[0] = sim::tech::workbench::blueprint("components");
                be.items[1] = sim::item::Stack::named("plate_iron", 5);
                be.items[2] = sim::item::Stack::named("copper_ingot", 3);
                be.items[4] = sim::item::Stack::named("glass", 2);
                squeezers.push(q);
                e.set(IVec3::new(13, Y + 1, 19), world::STONE);
            }
            // 挖掘机 + 斗轮（浮在空中，轮子底下一块石头先被挖），旁边创造电容供电；岩芯钻满电开钻
            if let (Some(t), Some(wt)) = (find("excavator"), find("bucket_wheel")) {
                let at = IVec3::new(18, Y, 4);
                let (cells, trig) = layout(t, at, false, 0);
                for (p, s) in cells {
                    e.set(p, s);
                }
                let (_, wtrig) = layout(wt, IVec3::ZERO, false, 3);
                for (p, s) in layout(wt, at + IVec3::ONE - wtrig, false, 3).0 {
                    e.set(p, s);
                }
                let u = sim::place::Use { pos: trig, face: 4, point: trig.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
                if !e.ie_hammer(&u) {
                    eprintln!("科技场景：excavator 没成形");
                }
                e.set(at + IVec3::new(1, -3, 1), r.default_of("stone").unwrap());
                e.set(at + IVec3::new(3, 1, 4), st("capacitor_creative", &[("west", "out")]));
            }
            {
                let q = IVec3::new(23, Y, 13);
                e.set(q - IVec3::Y, r.default_of("smooth_stone").unwrap());
                let s = st("sample_drill", &[("facing", "north")]);
                e.set(q, s);
                e.ie_placed(q, s);
                // 旁边摆一个岩芯样本（两种矿）、木箱里放一份
                let d = sim::tech::ItemData::Coresample { x: 23, z: 13, time: 0, veins: vec![("mineral/banded_iron".into(), 300, 0.8, 0.6), ("mineral/silt".into(), 0, 0.4, 0.4)] };
                let sample = sim::item::Stack::named("coresample", 1).map(|s| sim::item::Stack { tag: sim::tech::data_tag(&d), ..s });
                let cs = st("coresample", &[("facing", "south")]);
                e.set(q + IVec3::new(2, 0, 0), cs);
                e.entity(q + IVec3::new(2, 0, 0)).items = vec![sample];
                if let Some(c) = ie_crate {
                    e.entity(c).items[1] = sample;
                }
                // 电只够钻 50 刻：停在钻到一半（看钻头）
                let t = e.tech(q);
                t.energy = 2000;
                t.v[0] = 60;
            }
            // 发电：风车（4 片帆）转动能发电机、水车、充电站（放着电容）、外置加热器 + 熔炉、温差发电机
            {
                let d = IVec3::new(30, Y + 4, 13);
                e.set(d, st("dynamo", &[("facing", "north")]));
                let w = d - IVec3::Z;
                e.set(w, st("windmill", &[("facing", "north")]));
                let t = e.tech(w);
                t.v[0] = 4;
                t.v[2] = 0.1f32.to_bits() as i32;
                let m = IVec3::new(37, Y + 2, 13);
                let ws = st("watermill", &[("facing", "north")]);
                e.set(m, ws);
                e.ie_placed(m, ws);
                e.tech(m).v[2] = 0.05f32.to_bits() as i32;
                let c = IVec3::new(26, Y, 16);
                e.set(c, st("charging_station", &[("facing", "south")]));
                e.entity(c).items = vec![sim::item::Stack::named("capacitor_lv", 1)];
                e.tech(c).energy = 32000;
                e.set(IVec3::new(28, Y, 16), st("furnace_heater", &[("facing", "east")]));
                e.set(IVec3::new(29, Y, 16), st("furnace", &[("facing", "south")]));
                e.set(IVec3::new(31, Y, 16), r.default_of("thermoelectric_generator").unwrap());
            }
            // 传送带：一排往东进箱子（中间一节染红、一节盖玻璃）、上坡、红石带、分流带、抽取带（西边箱子）、竖直带（南边一节送进来）、投放带
            {
                let conv = |e: &mut sim::place::Edits, p: IVec3, name: &str, f: &str| {
                    e.set(p, st(name, &[("facing", f)]));
                    e.entity(p);
                    e.tech(p);
                };
                for x in 24..29 {
                    conv(e, IVec3::new(x, Y, 20), "conveyor_basic", "east");
                }
                e.tech(IVec3::new(26, Y, 20)).v[1] = 15;
                e.entity(IVec3::new(27, Y, 20)).items = vec![sim::item::Stack::named("glass", 1)];
                e.set(IVec3::new(29, Y, 20), st("chest", &[("facing", "west")]));
                conv(e, IVec3::new(24, Y, 22), "conveyor_basic", "east");
                e.tech(IVec3::new(24, Y, 22)).v[0] = 1;
                conv(e, IVec3::new(25, Y + 1, 22), "conveyor_basic", "east");
                e.set(IVec3::new(25, Y, 22), r.default_of("stone").unwrap());
                conv(e, IVec3::new(31, Y, 20), "conveyor_redstone", "east");
                conv(e, IVec3::new(33, Y, 20), "conveyor_splitter", "south");
                e.set(IVec3::new(35, Y, 20), st("chest", &[("facing", "east")]));
                conv(e, IVec3::new(36, Y, 20), "conveyor_extract", "east");
                conv(e, IVec3::new(38, Y, 20), "conveyor_vertical", "north");
                conv(e, IVec3::new(38, Y, 21), "conveyor_basic", "north");
                conv(e, IVec3::new(40, Y, 20), "conveyor_dropper", "east");
                e.entity(IVec3::new(35, Y, 20)).items[0] = sim::item::Stack::named("cobblestone", 20);
                // 溜槽：箱子上两节铁溜槽（东边传送带往里送），旁边一节斜的钢溜槽
                e.set(IVec3::new(42, Y, 20), st("chest", &[("facing", "north")]));
                for y in 1..3 {
                    let q = IVec3::new(42, Y + y, 20);
                    let c = st("chute_iron", &[("facing", "north")]);
                    e.set(q, c);
                }
                e.set(IVec3::new(43, Y + 1, 20), r.default_of("stone").unwrap());
                conv(e, IVec3::new(43, Y + 2, 20), "conveyor_basic", "west");
                for y in 1..3 {
                    let q = IVec3::new(42, Y + y, 20);
                    e.ie_placed(q, e.get(q));
                }
                let d = IVec3::new(44, Y, 22);
                e.set(d, st("chute_steel", &[("facing", "east"), ("diagonal", "true")]));
                e.set(IVec3::new(43, Y, 22), st("chute_colored_red", &[("facing", "north")]));
                e.ie_placed(IVec3::new(43, Y, 22), e.get(IVec3::new(43, Y, 22)));
            }
            // 液体：一排管子（中间往上、往南分叉，一节染红、一节盖钢脚手架）两头木桶 / 金属桶，泵、阀门、放液器
            {
                let mut pipes = vec![];
                for x in 24..29 {
                    pipes.push(IVec3::new(x, Y, 24));
                }
                pipes.push(IVec3::new(26, Y + 1, 24));
                pipes.push(IVec3::new(26, Y, 25));
                pipes.push(IVec3::new(30, Y, 26));
                for &q in &pipes {
                    e.set(q, r.default_of("fluid_pipe").unwrap());
                    e.tech(q);
                }
                e.set(IVec3::new(24, Y + 1, 24), r.default_of("wooden_barrel").unwrap());
                e.set(IVec3::new(28, Y + 1, 24), r.default_of("metal_barrel").unwrap());
                e.tech(IVec3::new(27, Y, 24)).v[1] = 15;
                e.tech(IVec3::new(25, Y, 24)).v[3] = r.item("steel_scaffolding_standard").map_or(0, |i| i as i32);
                let pump = r.default_of("fluid_pump").unwrap();
                e.set(IVec3::new(30, Y, 25), pump);
                e.ie_placed(IVec3::new(30, Y, 25), pump);
                e.set(IVec3::new(32, Y, 24), st("pipe_valve", &[("facing", "east")]));
                e.set(IVec3::new(34, Y, 24), r.default_of("fluid_placer").unwrap());
                // 分拣器：北面过滤铁锭（开标签），流体分拣器：下面过滤水、北面过滤岩浆
                let so = IVec3::new(36, Y, 24);
                e.set(so, r.default_of("sorter").unwrap());
                e.entity(so).items.resize(48, None);
                e.entity(so).items[16] = sim::item::Stack::named("iron_ingot", 1);
                e.entity(so).items[0] = sim::item::Stack::named("cobblestone", 1);
                e.sorter_set_cfg(so, 2, sim::tech::sorter::TAGS);
                if let Some(t) = sim::tech::sorter::tags_for(r.item("iron_ingot").unwrap_or_default()).first() {
                    e.sorter_set_tag(so, 16, t);
                }
                let fs = IVec3::new(38, Y, 24);
                e.set(fs, r.default_of("fluid_sorter").unwrap());
                e.fsorter_set(fs, 0, 0, sim::tech::fluid::water());
                e.fsorter_set(fs, 2, 3, sim::tech::fluid::fluid("lava"));
                e.sorter_set_cfg(fs, 2, 1);
                // 计量分配器（朝东，过滤 4 铁 2 煤，缓冲 3 铁，煤那格红色）、旋转台（朝上，顶着熔炉）
                let ba = IVec3::new(40, Y, 24);
                e.set(ba, r.with(r.default_of("item_batcher").unwrap(), "facing", "east"));
                e.entity(ba).items.resize(18, None);
                e.entity(ba).items[0] = sim::item::Stack::named("iron_ingot", 4);
                e.entity(ba).items[1] = sim::item::Stack::named("coal", 2);
                e.entity(ba).items[9] = sim::item::Stack::named("iron_ingot", 3);
                e.batcher_set_color(ba, 1, 14);
                e.set(IVec3::new(42, Y, 24), r.with(r.default_of("turntable").unwrap(), "facing", "up"));
                e.set(IVec3::new(42, Y + 1, 24), r.default_of("furnace").unwrap());
                // 灯：提灯、笼灯（亮）、电灯、探照灯（亮，朝上）
                e.set(IVec3::new(44, Y, 24), r.with(r.default_of("ie_lantern").unwrap(), "facing", "up"));
                e.set(IVec3::new(46, Y, 24), r.with(r.with(r.default_of("cagelamp").unwrap(), "facing", "up"), "active", "true"));
                e.set(IVec3::new(48, Y, 24), r.with(r.default_of("electric_lantern").unwrap(), "facing", "up"));
                let fl = IVec3::new(50, Y, 24);
                e.set(fl, r.with(r.with(r.default_of("floodlight").unwrap(), "facing", "up"), "active", "true"));
                // 灯头朝南（朝着相机）、往上抬 4 格（45°）
                e.tech(fl).v[1] = sim::place::S as i32 + 1;
                e.tech(fl).v[2] = 4;
                // 墙上的探照灯（贴西墙朝东）、挂在顶上的提灯
                e.set(IVec3::new(52, Y + 1, 24), r.default_of("stone").unwrap());
                e.set(IVec3::new(51, Y + 1, 24), r.with(r.with(r.default_of("floodlight").unwrap(), "facing", "west"), "active", "true"));
                e.tech(IVec3::new(51, Y + 1, 24)).v[1] = sim::place::S as i32 + 1;
                e.set(IVec3::new(44, Y + 2, 24), r.default_of("stone").unwrap());
                e.set(IVec3::new(44, Y + 1, 24), r.with(r.default_of("ie_lantern").unwrap(), "facing", "down"));
                // 杆子：木杆东西两条横臂（东边那条下面垫块石头，往下接）、钢杆、铝杆；木杆第 2 格西面横着一根末地烛（连上）
                for (x, n) in [(55, "treated_post"), (59, "steel_post"), (62, "alu_post")] {
                    let p = IVec3::new(x, Y, 24);
                    let s = r.default_of(n).unwrap();
                    e.set(p, s);
                    e.post_placed(p, s);
                }
                let top = IVec3::new(55, Y + 3, 24);
                for (d, dx) in [("east", 1), ("west", -1)] {
                    e.set(top + IVec3::X * dx, r.with(r.with(r.default_of("treated_post").unwrap(), "post_slave", "3"), "horizontal_offset", d));
                    e.post_refresh(top + IVec3::X * dx);
                }
                e.set(IVec3::new(56, Y + 2, 24), r.default_of("stone").unwrap());
                e.post_refresh(top + IVec3::X);
                e.post_refresh(top);
                e.set(IVec3::new(54, Y + 1, 24), r.with(r.default_of("end_rod").unwrap(), "facing", "east"));
                e.post_refresh(IVec3::new(55, Y + 1, 24));
                // 栈道（钢，北南栏杆，染红）、木栈道楼梯（朝南、两边栏杆）、钢斜坡一条四块（朝南升高）、贴顶的铝斜坡两块
                let cw = r.with(r.with(r.with(r.default_of("steel_catwalk").unwrap(), "north", "true"), "east", "true"), "dye", "red");
                e.set(IVec3::new(65, Y, 24), cw);
                e.set(IVec3::new(65, Y, 25), r.with(r.default_of("steel_catwalk").unwrap(), "west", "true"));
                let st = r.with(r.with(r.with(r.default_of("treated_catwalk_stairs").unwrap(), "facing", "south"), "railing_left", "true"), "railing_right", "true");
                e.set(IVec3::new(67, Y, 24), st);
                for i in 0..4 {
                    let sl = r.with(r.with(r.default_of("steel_slope").unwrap(), "facing", "south"), "slope", &format!("4_{i}"));
                    e.set(IVec3::new(69, Y, 24 + i), sl);
                }
                e.set(IVec3::new(71, Y + 2, 24), r.default_of("stone").unwrap());
                e.set(IVec3::new(71, Y + 2, 25), r.default_of("stone").unwrap());
                for i in 0..2 {
                    let sl = r.with(r.with(r.with(r.default_of("alu_slope").unwrap(), "facing", "south"), "ceiling", "true"), "slope", &format!("2_{i}"));
                    e.set(IVec3::new(71, Y + 1, 24 + i), sl);
                }
                for &q in &pipes {
                    e.pipe_refresh(q);
                }
            }
                        // 冲压机装板模、粉碎机，都充满电
            for (c, mold) in [(IVec3::new(8, Y, 13), Some("mold_plate")), (IVec3::new(-10, Y, 8), None)] {
                if let Some((m, _)) = e.mb_master(c, e.get(c)) {
                    if let Some(n) = mold {
                        e.entity(m).items = vec![sim::item::Stack::named(n, 1)];
                    }
                    e.tech(m).energy = 16000;
                }
            }
            if let Some(&m) = furnaces.get(1) {
                let id = e.get(m);
                for h in [IVec3::new(-1, 0, 1), IVec3::new(3, 0, 1)] {
                    if let Some(q) = e.mb_abs(m, id, h) {
                        let s = st("blastfurnace_preheater", &[("facing", "north")]);
                        e.set(q, s);
                        e.ie_placed(q, s);
                        e.tech(q).energy = 8000;
                    }
                }
            }
        });
        for (k, n) in ["iron_ingot", "copper_ingot", "gold_ingot"].into_iter().enumerate() {
            if let Some(it) = sim::item::Stack::named(n, 1) {
                self.camera.game.drops.spawn_item(glam::DVec3::new(24.4 + k as f64 * 1.3, Y as f64 + 0.2, 20.5), glam::DVec3::ZERO, it, 10);
            }
        }
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
        let v: Vec<f64> = view.split(',').filter_map(|t| t.parse().ok()).collect();
        let v = if v.len() == 5 { v } else { vec![0.5, Y as f64 + 2.0, -4.0, 0.0, 20.0] };
        let under = glam::DVec3::new(v[0], v[1] - 0.5, v[2]).floor().as_ivec3();
        interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut self.camera.game.lv, |e| e.set(under, r.default_of("glass").unwrap()));
        let c = &mut self.camera;
        c.game.player.pos = glam::DVec3::new(v[0], v[1], v[2]);
        c.game.player.old_pos = c.game.player.pos;
        (c.game.player.y_rot, c.game.player.x_rot) = (v[3] as f32, v[4] as f32);
        if let Some(m) = oven.filter(|_| view.split(',').any(|t| t == "coke")) {
            self.open_block(sim::uses::Menu::Device(m));
        }
        for (t, i) in [("bf", 0), ("abf", 1), ("alloy", 2)] {
            if let Some(&m) = furnaces.get(i).filter(|_| view.split(',').any(|v| v == t)) {
                self.open_block(sim::uses::Menu::Device(m));
            }
        }
        for (t, i) in [("sq", 0), ("fe", 1), ("ref", 2), ("mix", 3), ("arc", 4), ("asm", 5), ("awb", 6), ("wb", 7)] {
            if let Some(&m) = squeezers.get(i).filter(|_| view.split(',').any(|v| v == t)) {
                self.open_block(sim::uses::Menu::Device(m));
            }
        }
        if let Some(m) = radio.filter(|_| view.split(',').any(|v| v == "radio")) {
            self.open_block(sim::uses::Menu::Device(m));
        }
        // 沉浸原油：钻井架（在钻）、抽油机（在抽）、勘测仪；展示框里一张勘测图
        let mut ip = std::collections::HashMap::new();
        interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut self.camera.game.lv, |e| {
            use sim::tech::multiblock::{find, layout};
            for x in -40..=-15 {
                for z in 36..=64 {
                    e.set(IVec3::new(x, Y - 1, z), r.default_of("smooth_stone").unwrap());
                }
            }
            for (name, at) in [
                ("derrick", IVec3::new(-36, Y, 40)),
                ("pumpjack", IVec3::new(-26, Y, 40)),
                ("distillation_tower", IVec3::new(-39, Y, 52)),
                ("hydrotreater", IVec3::new(-33, Y, 52)),
                ("oiltank", IVec3::new(-28, Y, 52)),
                ("coker_unit", IVec3::new(-20, Y, 52)),
            ] {
                let Some(t) = find(name) else {
                    eprintln!("科技场景：没有多方块 {name}");
                    continue;
                };
                let (cells, trig) = layout(t, at, false, 0);
                for (p, s) in cells {
                    e.set(p, s);
                }
                let u = sim::place::Use { pos: trig, face: 4, point: trig.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
                if !e.ie_hammer(&u) {
                    eprintln!("科技场景：{name} 没成形");
                }
            }
            let sv = r.default_of("seismic_survey").unwrap();
            let q = IVec3::new(-18, Y, 40);
            e.set(q, sv);
            e.ie_placed(q, sv);
            e.tech(q).v[0] = 4;
            let keys: Vec<IVec3> = e.lv.entities.keys().copied().filter(|p| p.x < -14 && p.z >= 36).collect();
            for p in keys {
                let id = e.get(p);
                if r.is(id, "multiblockslave", "true") {
                    continue;
                }
                match sim::tech::machine::mb_of(id) {
                    Some(sim::tech::machine::Mb::Derrick) => {
                        ip.insert("derrick", p);
                        let t = e.tech(p);
                        t.v[1] = 1;
                        t.energy = 9000;
                        if let Some(k) = t.tanks.first_mut() {
                            *k = sim::tech::fluid::Tank { fluid: sim::tech::fluid::fluid("minecraft:water"), amount: 3000 };
                        }
                    }
                    Some(sim::tech::machine::Mb::Pumpjack) => {
                        ip.insert("pumpjack", p);
                        e.tech(p).v[0] = 1;
                    }
                    // 炼油设备：罐里放些东西、在干活
                    Some(k @ (sim::tech::machine::Mb::DistillationTower | sim::tech::machine::Mb::Hydrotreater | sim::tech::machine::Mb::OilTank | sim::tech::machine::Mb::Coker)) => {
                        use sim::tech::fluid::{Tank, fluid};
                        use sim::tech::machine::Mb;
                        e.mb_prepare(p, k);
                        let tk = |n: &str, a: i32| Tank { fluid: fluid(n), amount: a };
                        let t = e.tech(p);
                        match k {
                            Mb::DistillationTower => {
                                ip.insert("dist", p);
                                t.energy = 12000;
                                t.v[0] = 1;
                                t.tanks = vec![tk("immersivepetroleum:crudeoil", 15000), tk("immersivepetroleum:lubricant", 2000), tk("immersivepetroleum:diesel_sulfur", 6000), tk("immersivepetroleum:kerosene", 4000), tk("immersivepetroleum:naphtha", 3000)];
                            }
                            Mb::Hydrotreater => {
                                ip.insert("hydro", p);
                                t.energy = 5000;
                                t.v[0] = 1;
                                t.tanks = vec![tk("immersivepetroleum:diesel_sulfur", 9000), tk("minecraft:water", 4000), tk("immersivepetroleum:diesel", 3000)];
                            }
                            Mb::OilTank => {
                                t.tanks = vec![tk("immersivepetroleum:crudeoil", 600_000)];
                            }
                            _ => {
                                ip.insert("coker", p);
                                t.energy = 20000;
                                t.tanks = vec![tk("minecraft:water", 8000), tk("immersivepetroleum:diesel_sulfur", 5000), tk("immersivepetroleum:diesel_sulfur", 1200), tk("minecraft:water", 3000)];
                                t.ext = vec![1, 30, 14, 0, 1, 4, 0, 24, 0, 1];
                                e.entity(p).items[0] = sim::item::Stack::named("bitumen", 40);
                            }
                        }
                    }
                    _ => {}
                }
            }
        });
        // 沉浸原油小件：便携发电机（在烧）、火炬塔（红石开着在烧）、抽油机旁的自动润滑器
        interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut self.camera.game.lv, |e| {
            use sim::tech::fluid::{Tank, fluid};
            let tk = |n: &str, a: i32| Tank { fluid: fluid(n), amount: a };
            let g = r.with(r.default_of("gas_generator").unwrap(), "facing", "north");
            let q = IVec3::new(-16, Y, 44);
            e.set(q, g);
            e.ie_placed(q, g);
            let t = e.tech(q);
            t.tanks = vec![tk("immersivepetroleum:gasoline", 6000)];
            t.energy = 30000;
            let f = r.default_of("flarestack").unwrap();
            let q = IVec3::new(-16, Y, 48);
            e.set(q, f);
            e.ie_placed(q, f);
            e.tech(q).tanks = vec![tk("immersivepetroleum:naphtha", 8000)];
            e.set(q + IVec3::X, r.default_of("redstone_block").unwrap());
            if let Some(&m) = ip.get("pumpjack")
                && let Some(k) = sim::tech::machine::mb_of(e.get(m))
                && let Some((q, d)) = sim::tech::ipsmall::lube_ghost(m, e.get(m), k)
            {
                let l = r.with(r.default_of("auto_lubricator").unwrap(), "facing", world::blocks::DIR_NAMES[d]);
                e.set(q, l);
                e.ie_placed(q, l);
                e.tech(q).tanks = vec![tk("immersivepetroleum:lubricant", 6000)];
            }
        });
        let scan = self.camera.game.lv.survey(-18, 40);
        let tag = sim::tech::data_tag(&sim::tech::ItemData::Survey(scan));
        self.camera.game.lv.frames.push(sim::things::Frame { pos: IVec3::new(-20, Y + 1, 44), dir: 3, glow: false, item: sim::item::Stack::named("survey_result", 1).map(|s| sim::item::Stack { tag, ..s }), rot: 0 });
        for name in ["derrick", "dist", "hydro", "coker"] {
            if let Some(&m) = ip.get(name).filter(|_| view.split(',').any(|v| v == name)) {
                self.open_block(sim::uses::Menu::Device(m));
            }
        }
        if view.split(',').any(|v| v == "survey")
            && let Some(sim::tech::ItemData::Survey(d)) = sim::tech::item_data(tag)
            && let Some(p) = survey::SurveyPage::new(d)
        {
            self.open_page(guns::ui::Page::Survey(Box::new(p)));
        }
        // 通用机械（只留终极线缆 / 管道 / 物流管道、终极能量立方、终极流体储罐、太阳能发电机）：
        // 立方 → 线缆 → 立方；储罐（装水）；管道一排；太阳能发电机；箱子 → 物流管道 → 箱子
        interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut self.camera.game.lv, |e| {
            let at = |x: i32, y: i32, z: i32| IVec3::new(100 + x, Y + y, z);
            let st = |n: &str, props: &[(&str, &str)]| props.iter().fold(r.default_of(n).unwrap(), |s, (k, v)| r.with(s, k, v));
            for x in -2..14 {
                for z in -2..16 {
                    e.set(at(x, -1, z), r.default_of("smooth_stone").unwrap());
                }
            }
            let put = |e: &mut sim::place::Edits, p: IVec3, n: &str, props: &[(&str, &str)]| {
                if r.default_of(n).is_none() {
                    eprintln!("科技场景：没有 {n}");
                    return;
                }
                e.set(p, st(n, props));
                if let Some(s) = sim::item::Stack::named(n, 1) {
                    e.ie_unpack(p, s);
                }
            };
            put(e, at(0, 0, 0), "ultimate_energy_cube", &[("facing", "east")]);
            e.mek(at(0, 0, 0)).energy = 200_000_000;
            for x in 1..4 {
                put(e, at(x, 0, 0), "ultimate_universal_cable", &[]);
            }
            put(e, at(4, 0, 0), "ultimate_energy_cube", &[("facing", "north")]);
            put(e, at(0, 0, 3), "ultimate_fluid_tank", &[]);
            e.fluid_fill(at(0, 0, 3), 1, sim::tech::fluid::Fs { fluid: sim::tech::fluid::water(), amount: 48_000, press: false }, true);
            for x in 1..4 {
                put(e, at(x, 0, 8), "ultimate_mechanical_pipe", &[]);
            }
            put(e, at(0, 0, 10), "solar_generator", &[("facing", "north")]);
            e.set(at(0, 1, 10), r.default_of("air").unwrap());
            let a = at(0, 0, 13);
            for q in [a, a + IVec3::new(5, 0, 0)] {
                e.set(q, r.default_of("chest").unwrap());
            }
            for dx in 1..5 {
                put(e, a + IVec3::new(dx, 0, 0), "ultimate_logistical_transporter", &[]);
            }
            e.mek(a + IVec3::new(2, 0, 0)).set_n(sim::tech::mek::logistic::N_COLOR, 13);
            e.mek_net_touch(a + IVec3::new(2, 0, 0));
            e.put_into(a + IVec3::new(1, 0, 0), sim::place::W, sim::item::Stack::named("iron_ingot", 8).unwrap());
        });
        // 投影仪：快捷栏第 9 格放一个已放下的抽油机投影（第一层先摆两块对的、一块错的）；projector 视图开选择界面
        {
            let st = sim::tech::projector::Settings { mb: Some("pumpjack".into()), pos: Some([-24, Y, 64]), mode: 1, rot: 0, mirror: false };
            self.camera.game.inv.items[8] = sim::item::Stack::named("projector", 1).map(|s| sim::item::Stack { tag: st.tag(), ..s });
            if let Some(mb) = st.structure() {
                let infos = sim::tech::projector::projection(mb, 0, false);
                interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut self.camera.game.lv, |e| {
                    for i in infos.iter().filter(|i| i.layer == 0).take(2) {
                        e.set(i.pos + IVec3::new(-24, Y, 64), i.state);
                    }
                    if let Some(i) = infos.iter().filter(|i| i.layer == 0).nth(4) {
                        e.set(i.pos + IVec3::new(-24, Y, 64), r.default_of("dirt").unwrap());
                    }
                });
            }
            if view.split(',').any(|v| v == "projector") {
                let st = sim::tech::projector::Settings { mb: Some("distillation_tower".into()), ..sim::tech::projector::Settings::default() };
                let s = sim::item::Stack::named("projector", 1).map(|s| sim::item::Stack { tag: st.tag(), ..s });
                self.camera.game.inv.items[self.camera.game.inv.selected] = s;
                if let Some(s) = s {
                    self.open_page(guns::ui::Page::Projector(Box::new(projector::ProjectorPage::new(false, s))));
                }
            }
        }
        // 展示框里的零件蓝图（转角 1 = 第 2 个配方的线稿），挂在工作台旁边一块石头的北面
        self.camera.game.lv.frames.push(sim::things::Frame { pos: IVec3::new(13, Y + 1, 18), dir: 5, glow: false, item: sim::tech::workbench::blueprint("components"), rot: 1 });
        // hold-物品名：手里拿着它（看叠加提示）
        for n in view.split(',').filter_map(|v| v.strip_prefix("hold-")) {
            self.camera.game.inv.items[self.camera.game.inv.selected] = sim::item::Stack::named(n, 1);
        }
        if let Some(m) = shelf.filter(|_| view.split(',').any(|v| v == "shelf")) {
            self.open_block(sim::uses::Menu::Device(m));
        }
        if let Some(m) = ie_crate.filter(|_| view.split(',').any(|v| v == "crate")) {
            self.open_block(sim::uses::Menu::Device(m));
        }
        for (t, x) in [("sorter", 36), ("fsorter", 38), ("batcher", 40)] {
            if view.split(',').any(|v| v == t) {
                self.open_block(sim::uses::Menu::Device(IVec3::new(x, Y, 24)));
            }
        }
        if let Some(m) = cl.filter(|_| view.split(',').any(|v| v == "cl")) {
            self.open_block(sim::uses::Menu::Device(m));
        }
        if let Some(q) = mif.filter(|_| view.split(',').any(|v| v == "mif")) {
            self.open_block(sim::uses::Menu::Config(q));
        }
        // 通用机械：终极能量立方、装了水的储罐、太阳能发电机；mekside = 能量立方开着面配置窗口
        for (t, q) in [("mekcube", IVec3::new(104, Y, 0)), ("mekside", IVec3::new(104, Y, 0)), ("mekft", IVec3::new(100, Y, 3)), ("meksolar", IVec3::new(100, Y, 10))] {
            if view.split(',').any(|v| v == t) {
                self.open_block(sim::uses::Menu::Device(q));
                if t == "mekside"
                    && let Some(p) = self.gui.as_mut().and_then(|g| g.screen.as_mut()).and_then(|s| s.panel.as_mut())
                {
                    p.mek_open_side();
                }
            }
        }
        // dev@x,z：打开 (x, Y, z) 的方块界面
        for v in view.split(',') {
            if let Some(xz) = v.strip_prefix("dev@")
                && let Some((x, z)) = xz.split_once('_')
                && let (Ok(x), Ok(z)) = (x.parse::<i32>(), z.parse::<i32>())
            {
                self.open_block(sim::uses::Menu::Device(IVec3::new(x, Y, z)));
            }
        }
        if view.split(',').any(|v| v == "logic") {
            self.open_block(sim::uses::Menu::Device(IVec3::new(20, Y, -1)));
        }
        if view.split(',').any(|v| v == "ctab") {
            self.open_block(sim::uses::Menu::Device(IVec3::new(64, Y, -1)));
        }
        if view.split(',').any(|v| v == "toolbox") {
            self.open_block(sim::uses::Menu::Device(IVec3::new(60, Y, -1)));
        }
        if view.split(',').any(|v| v == "htoolbox") {
            let mut items = vec![None; sim::tech::toolbox::SLOTS];
            items[1] = sim::item::Stack::named("apple", 3);
            items[5] = sim::item::Stack::named("screwdriver", 1);
            let tag = self.camera.game.lv.pack(items);
            let sel = self.camera.game.inv.selected;
            self.camera.game.inv.items[sel] = sim::item::Stack::named("toolbox", 1).map(|s| sim::item::Stack { tag, ..s });
            self.open_toolbox(Some(sel));
        }
        if let Some(m) = cloche.filter(|_| view.split(',').any(|v| v == "cloche")) {
            self.open_block(sim::uses::Menu::Device(m));
        }
        if let Some(m) = ctable.filter(|_| view.split(',').any(|v| v == "ctable")) {
            self.open_block(sim::uses::Menu::Device(m));
        }
        for (t, x) in [("rs", 12), ("probe", 13), ("cell", 14), ("timer", 15), ("siren", 16), ("board", 17)] {
            if view.split(',').any(|v| v == t) {
                self.open_block(sim::uses::Menu::Config(IVec3::new(x, Y, -1)));
            }
        }
        // CC：cc = 开系统电脑的界面，ccpocket = 开口袋电脑的界面，cchand = 拿着开着的口袋电脑。开机先跑一段带中文的 startup
        let startup = "term.setTextColor(colors.yellow) print(os.version()) term.setTextColor(colors.white)\nuterm.print(\"你好，世界！系统电脑\")\nterm.blit(\"colours\", \"0123456\", \"fedcba9\") print()\n";
        let next = |lv: &mut sim::level::Level| {
            let cc = lv.cc();
            let d = cc.dir().join("computer");
            let n = (0..).find(|i| !d.join(i.to_string()).exists()).unwrap_or(0);
            let _ = std::fs::create_dir_all(d.join(n.to_string()));
            let _ = std::fs::write(d.join(n.to_string()).join("startup.lua"), startup);
        };
        if view.split(',').any(|v| v == "ccaudio") {
            let p = IVec3::new(5, Y, 2);
            let cc = self.camera.game.lv.cc();
            let d = cc.dir().join("computer");
            let n = (0..).find(|i| !d.join(i.to_string()).exists()).unwrap_or(0);
            let _ = std::fs::create_dir_all(d.join(n.to_string()));
            let _ = std::fs::write(d.join(n.to_string()).join("startup.lua"), "local s = {} for i = 1, 48000 do s[i] = math.floor(math.sin(i / 48000 * 2 * math.pi * 440) * 100) end print(speaker.playAudio(s, 1)) print(audio.play('t.mp3'))\n");
            if let Ok(m) = std::env::var("CC_TEST_MP3") {
                let _ = std::fs::copy(m, d.join(n.to_string()).join("t.mp3"));
            }
            let mut id = 0;
            interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut self.camera.game.lv, |e| id = e.cc_use(p));
            std::thread::sleep(std::time::Duration::from_millis(300));
            self.open_block(sim::uses::Menu::Cc(p, id));
        }
        if view.split(',').any(|v| v == "cc") {
            let p = IVec3::new(5, Y, 2);
            next(&mut self.camera.game.lv);
            let mut id = 0;
            interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut self.camera.game.lv, |e| id = e.cc_use(p));
            std::thread::sleep(std::time::Duration::from_millis(300));
            self.open_block(sim::uses::Menu::Cc(p, id));
        }
        if view.split(',').any(|v| v == "ccpocket" || v == "cchand") {
            next(&mut self.camera.game.lv);
            let sel = self.camera.game.inv.selected;
            self.camera.game.inv.items[sel] = sim::item::Stack::named("system_pocket_computer", 1);
            self.camera.game.inv.offhand = None;
            let at = self.camera.game.player.pos;
            if let Some(s) = self.camera.game.inv.items[sel].as_mut() {
                let id = self.camera.game.lv.cc_pocket_use(s, at);
                if view.split(',').any(|v| v == "ccpocket") {
                    self.camera.pocket = Some(id);
                }
            }
        }
    }

    fn food_kc_scene(&mut self, view: &str) {
        use glam::IVec3;
        let r = world::blocks::reg();
        let id = |n: &str| r.default_of(n).unwrap_or(world::STONE);
        let st = |n: &str, k: u8| sim::item::Stack::named(n, k);
        let w = &mut WorldEdit(&mut self.streamer, &self.lod);
        interact::edit(w, &mut self.camera.game.lv, |e| {
            let lit = r.with(r.with(id("cookery_stove"), "lit", "true"), "facing", "north");
            for x in [-4, -2, 0] {
                e.set(IVec3::new(x, 64, 3), lit);
            }
            let pot = IVec3::new(-4, 65, 3);
            e.set(pot, r.with(r.with(id("pot"), "has_oil", "true"), "show_oil", "true"));
            for (i, n) in ["beef", "carrot", "potato"].iter().enumerate() {
                e.entity(pot).items[i] = st(n, 1);
            }
            let a = IVec3::new(-2, 65, 3);
            e.set(a, id("stockpot"));
            e.entity(a).items.resize(11, None);
            e.entity(a).data = [1, 0, 0, 0];
            for (i, n) in ["beef", "carrot", "potato", "cookery_tomato"].iter().enumerate() {
                e.entity(a).items[i] = st(n, 1);
            }
            let b = IVec3::new(0, 65, 3);
            e.set(b, id("stockpot"));
            e.entity(b).items.resize(11, None);
            e.entity(b).items[9] = st("beef_meatball_soup", 4);
            e.entity(b).data = [3, 0, 3, 0];
            e.entity(b).home().recipe = 1;
            e.set(IVec3::new(2, 64, 3), r.with(id("oil_pot"), "has_oil", "true"));
            e.set(IVec3::new(3, 64, 3), r.with(r.with(id("enamel_basin"), "has_lid", "false"), "oil_count", "12"));
            e.set(IVec3::new(-4, 64, 6), r.with(id("dongpo_pork"), "facing", "north"));
            e.set(IVec3::new(-2, 64, 6), r.with(r.with(id("suspicious_stir_fry"), "facing", "north"), "bites", "1"));
            let ribs = r.with(id("braised_pork_ribs"), "facing", "north");
            e.set(IVec3::new(1, 64, 6), r.with(ribs, "position", "1"));
            e.set(IVec3::new(0, 64, 6), r.with(ribs, "position", "0"));
            e.set(IVec3::new(3, 64, 6), r.with(id("four_joy_meatball_soup"), "facing", "north"));
            e.set(IVec3::new(0, 66, -1), id("glass"));
            e.set(IVec3::new(-1, 69, -5), id("glass"));
            // 蒸笼两层、石磨（磨着小麦）、冷切火腿（吃过 3 口）：照玩家的做法放（九格要一起出现）
            let far = sim::Aabb::at_feet(glam::DVec3::new(0.0, 200.0, 0.0), 0.6, 1.8);
            let put = |e: &mut sim::place::Edits, n: &str, p: IVec3| {
                let u = sim::place::Use { pos: p - IVec3::Y, face: 2, point: glam::DVec3::new(p.x as f64 + 0.5, p.y as f64, p.z as f64 + 0.5), inside: false, yaw: 0.0, pitch: 30.0, shift: false };
                e.place(r.item(n).unwrap_or(world::STONE), u, &far);
            };
            let sm = IVec3::new(5, 64, 3);
            put(e, "steamer", sm);
            put(e, "steamer", sm + IVec3::Y);
            put(e, "steamer", sm + IVec3::Y);
            for (k, n) in ["dough", "beef", "cookery_rice", "cod"].iter().enumerate() {
                if let Some(b) = e.lv.entities.get_mut(&sm) && b.items.len() > k {
                    b.items[k] = st(n, 1);
                }
            }
            let mc = IVec3::new(-7, 64, 7);
            put(e, "millstone", mc);
            if let Some(b) = e.lv.entities.get_mut(&mc) && !b.items.is_empty() {
                b.items[0] = st("wheat", 6);
            }
            let hc = IVec3::new(6, 64, 7);
            put(e, "cold_cut_ham_slices", hc);
            let h = e.get(hc);
            e.set(hc, r.with(h, "bites", "3"));
        });
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
        c.game.player.pos = match view {
            "low" => glam::DVec3::new(-0.5, 65.0, -1.0),
            "far" => glam::DVec3::new(-0.5, 70.0, -4.5),
            _ => glam::DVec3::new(0.5, 67.0, -0.5),
        };
        c.game.player.old_pos = c.game.player.pos;
        (c.game.player.y_rot, c.game.player.x_rot) = match view {
            "low" => (0.0, 25.0),
            "far" => (0.0, 42.0),
            _ => (0.0, 50.0),
        };
    }

    /// 森罗的装饰：辣椒串、蘑菇串、凳子、长凳、椅子（铺地毯）、桌子（铺地毯、摆东西）、八仙桌、盘子、竹筒饭、杯子、奶茶、灯笼、草垛、油块。
    fn food_deco_scene(&mut self, view: &str) {
        use glam::IVec3;
        let r = world::blocks::reg();
        let id = |n: &str| r.default_of(n).unwrap_or(world::STONE);
        let st = |n: &str, k: u8| sim::item::Stack::named(n, k);
        let w = &mut WorldEdit(&mut self.streamer, &self.lod);
        interact::edit(w, &mut self.camera.game.lv, |e| {
            let far = sim::Aabb::at_feet(glam::DVec3::new(0.0, 200.0, 0.0), 0.6, 1.8);
            // 朝南看（yaw 0）放：东西正面朝北对着镜头
            let put = |e: &mut sim::place::Edits, n: &str, p: IVec3| {
                let u = sim::place::Use { pos: p - IVec3::Y, face: 2, point: glam::DVec3::new(p.x as f64 + 0.5, p.y as f64, p.z as f64 + 0.5), inside: false, yaw: 0.0, pitch: 30.0, shift: false };
                e.place(r.item(n).unwrap_or(world::STONE), u, &far);
            };
            e.set(IVec3::new(0, 66, -1), id("glass"));
            e.set(IVec3::new(-1, 69, -5), id("glass"));
            // 横梁挂辣椒串、蘑菇串（两节）
            for x in 3..=6 {
                e.set(IVec3::new(x, 67, 3), id("oak_planks"));
            }
            e.set(IVec3::new(3, 66, 3), id("chili_ristra"));
            e.set(IVec3::new(3, 65, 3), id("chili_ristra"));
            e.set(IVec3::new(5, 66, 3), r.with(id("strung_mushrooms"), "sheared", "true"));
            put(e, "cook_stool_oak", IVec3::new(1, 64, 3));
            for x in [-1, 0] {
                put(e, "long_bench", IVec3::new(x, 64, 3));
            }
            let chair = IVec3::new(-2, 64, 3);
            put(e, "chair_oak", chair);
            e.set(chair, r.with(e.get(chair), "has_carpet", "true"));
            e.entity(chair).items[0] = st("red_carpet", 1);
            put(e, "chair_spruce", IVec3::new(-3, 64, 3));
            // 两张桌子拼一起，铺蓝地毯，摆 1 样和 4 样
            let (t1, t2) = (IVec3::new(-5, 64, 3), IVec3::new(-6, 64, 3));
            put(e, "table_oak", t1);
            put(e, "table_oak", t2);
            for (t, things) in [(t1, &["apple"][..]), (t2, &["bread", "cookery_tomato", "carrot", "pumpkin"][..])] {
                e.set(t, r.with(e.get(t), "has_carpet", "true"));
                e.entity(t).items[4] = st("light_blue_carpet", 1);
                for (i, n) in things.iter().enumerate() {
                    e.entity(t).items[i] = st(n, 1);
                }
            }
            put(e, "eight_immortals_table", IVec3::new(5, 64, 6));
            for (x, n) in [(2, "baozi_plate"), (1, "berry_platter"), (0, "bamboo_tube_rice"), (-1, "empty_cup"), (-2, "barley_tea"), (-3, "clay_pot_milk_tea"), (-4, "red_lantern"), (-5, "straw_block"), (-6, "oil_block")] {
                put(e, n, IVec3::new(x, 64, 6));
            }
            for _ in 0..2 {
                put(e, "bamboo_tube_rice", IVec3::new(0, 64, 6));
            }
            let tea = IVec3::new(-2, 64, 6);
            e.set(tea, r.with(r.with(e.get(tea), "cup_count", "3"), "tea_count", "2"));
            // 后排：砧板（鳕鱼切了两刀）、竹筛、果篮、厨具架（挂在墙上）、烤肉架（通电在转）
            let board = IVec3::new(2, 64, 9);
            put(e, "chopping_board", board);
            let ri = sim::food::recipes("kaleidoscope_cookery:chopping_board").iter().position(|x| x.raw["model_id"].as_str() == Some("kaleidoscope_cookery:cooked_cod"));
            e.entity(board).items[0] = st("cooked_cod", 1);
            e.entity(board).data[0] = 2;
            e.entity(board).home().recipe = ri.map_or(0, |i| i as u16 + 1);
            let tray = IVec3::new(0, 64, 9);
            put(e, "bamboo_tray", tray);
            for (i, (n, k)) in [("fresh_tea_leaves", 1), ("kelp", 20), ("cookery_rice", 64), ("dried_kelp", 3)].iter().enumerate() {
                e.entity(tray).items[i] = st(n, *k);
            }
            let fruit = IVec3::new(-2, 64, 9);
            put(e, "fruit_basket", fruit);
            for (i, n) in ["apple", "carrot", "golden_apple", "potato", "beetroot", "melon_slice"].iter().enumerate() {
                e.entity(fruit).items[i] = st(n, 1);
            }
            e.set(IVec3::new(-4, 65, 10), id("oak_planks"));
            let racks = IVec3::new(-4, 65, 9);
            e.set(racks, r.with(id("kitchenware_racks"), "facing", "north"));
            e.entity(racks).items[0] = st("iron_sword", 1);
            e.entity(racks).items[1] = st("iron_kitchen_knife", 1);
            let spit = IVec3::new(-6, 64, 9);
            put(e, "shawarma_spit", spit);
            e.set(IVec3::new(-7, 64, 9), id("redstone_block"));
            e.entity(spit).items = vec![st("beef", 8), st("cooked_beef", 8)];
            e.entity(spit).data[0] = 600;
            // 最后一排：茶壶（篝火上煮好了）、垃圾桶、茶旗（立着的两面 + 挂墙上的）、菜谱（地上 + 墙上）
            e.set(IVec3::new(2, 64, 12), id("campfire"));
            let pot = IVec3::new(2, 65, 12);
            put(e, "teapot", pot);
            let be = e.entity(pot);
            be.items = vec![None, st("barley_tea", 12)];
            be.data = [2, 1, 0, 1];
            let can = IVec3::new(0, 64, 12);
            put(e, "trash_can", can);
            e.entity(can).items = vec![st("rotten_flesh", 3), st("dirt", 5), None];
            put(e, "tea_banner", IVec3::new(-2, 64, 12));
            put(e, "tea_banner", IVec3::new(-3, 64, 12));
            e.entity(IVec3::new(-3, 64, 12)).data[..2].copy_from_slice(&[12, 1]);
            e.set(IVec3::new(-5, 66, 13), id("oak_planks"));
            let wb = IVec3::new(-5, 66, 12);
            e.set(wb, r.with(r.with(id("tea_banner"), "face", "wall"), "facing", "north"));
            e.entity(wb).data[..2].copy_from_slice(&[6, 3]);
            let dish = sim::food::recipes("kaleidoscope_cookery:pot").iter().find_map(|x| x.out);
            let tag = e.lv.pack(vec![dish, st("pot", 1), st("egg", 1), st("cookery_rice", 1)]);
            let card = sim::item::Stack::named("recipe_item", 1).map(|s| sim::item::Stack { tag, ..s });
            let rb = IVec3::new(-7, 64, 12);
            put(e, "recipe_item", rb);
            e.entity(rb).items = vec![card];
            e.set(IVec3::new(-8, 65, 13), id("oak_planks"));
            let rw = IVec3::new(-8, 65, 12);
            e.set(rw, r.with(r.with(id("recipe_block"), "face", "wall"), "facing", "north"));
            e.entity(rw).items = vec![card];
        });
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Creative);
        c.game.player.flying = true;
        (c.game.player.pos, c.game.player.y_rot, c.game.player.x_rot) = match view {
            "low" => (glam::DVec3::new(-0.5, 65.0, -1.0), 0.0, 15.0),
            "back" => (glam::DVec3::new(-2.5, 65.5, 7.0), 0.0, 20.0),
            "side" => (glam::DVec3::new(-2.5, 65.0, 11.5), 90.0, 0.0),
            "side2" => (glam::DVec3::new(-8.0, 65.0, 11.5), 270.0, 0.0),
            _ => (glam::DVec3::new(-0.5, 70.0, -4.5), 0.0, 38.0),
        };
        c.game.player.old_pos = c.game.player.pos;
        // 戴草帽，从正面看自己
        if view == "hat" {
            c.game.inv.armor[3] = sim::item::Stack::named("straw_hat_flower", 1);
            c.game.player.flying = false;
            c.cycle_camera();
            c.cycle_camera();
        }
    }

    fn packs_scene(&mut self, what: &str) {
        use glam::{DVec3, IVec3};
        use inventory::Stack;
        let w = &mut WorldEdit(&mut self.streamer, &self.lod);
        let lv = &mut self.camera.game.lv;
        let id = |n: &str| world::blocks::reg().default_of(n).unwrap_or(world::STONE);
        const PLANTS: [&str; 24] = [
            "short_grass", "fern", "poppy", "dandelion", "allium", "azure_bluet", "blue_orchid", "cornflower", "oxeye_daisy", "lily_of_the_valley", "red_tulip", "orange_tulip",
            "white_tulip", "pink_tulip", "wither_rose", "torchflower", "dead_bush", "brown_mushroom", "red_mushroom", "oak_sapling", "birch_sapling", "cherry_sapling", "sweet_berry_bush", "short_grass",
        ];
        const TALL: [&str; 6] = ["tall_grass", "large_fern", "sunflower", "lilac", "rose_bush", "peony"];
        interact::edit(w, lv, |e| {
            for (k, n) in PLANTS.iter().enumerate() {
                e.set(IVec3::new(-6 + (k % 12) as i32, 64, 3 + (k / 12) as i32), id(n));
            }
            for (k, n) in TALL.iter().enumerate() {
                let p = IVec3::new(-6 + k as i32 * 2, 64, 6);
                let r = world::blocks::reg();
                e.set(p, r.with(id(n), "half", "lower"));
                e.set(p + IVec3::Y, r.with(id(n), "half", "upper"));
            }
        });
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Survival);
        c.game.player.flying = false;
        let st = |n: &str| Stack::named(n, 1);
        let ores = ["iron_ingot", "gold_ingot", "copper_ingot", "netherite_ingot", "diamond", "emerald", "redstone", "lapis_lazuli", "coal", "raw_iron", "amethyst_shard", "quartz"];
        for (k, n) in ores[..9].iter().enumerate() {
            c.game.inv.items[k] = st(n);
        }
        c.game.inv.selected = 0;
        for (k, n) in ores.iter().enumerate() {
            if let Some(s) = st(n) {
                c.game.drops.spawn_item(DVec3::new(-5.5 + k as f64 * 0.9, 64.1, 1.6), DVec3::ZERO, s, 400);
            }
        }
        match what {
            "back" => c.camera_type = camera::CameraType::ThirdFront,
            "gui" => self.open_inventory(),
            _ => {}
        }
    }

    /// 检查用的场景：照玩家的做法一个个放下去（走 Edits::place，不直接写方块）。
    fn live_scene(&mut self) {
        use glam::{DVec3, IVec3};
        use sim::place::Use;
        let w = &mut WorldEdit(&mut self.streamer, &self.lod);
        let lv = &mut self.camera.game.lv;
        let far = sim::Aabb::at_feet(DVec3::new(0.0, 200.0, 0.0), 0.6, 1.8);
        // 放在某块地面上；yaw 180 = 面朝北（-Z），东西正对 +Z
        let mut put = |name: &str, x: i32, y: i32, z: i32, yaw: f32| {
            let u = Use { pos: IVec3::new(x, y - 1, z), face: 2, point: DVec3::new(x as f64 + 0.5, y as f64, z as f64 + 0.5), inside: false, yaw, pitch: 30.0, shift: false };
            let id = world::blocks::reg().item(name).unwrap_or(world::STONE);
            interact::edit(w, lv, |e| e.place(id, u, &far)).map(|p| p.0)
        };
        put("red_bed", -4, 64, 4, 180.0);
        put("oak_sign", -2, 64, 4, 180.0);
        put("chest", 0, 64, 4, 180.0);
        put("chest", 1, 64, 4, 180.0);
        put("ender_chest", 3, 64, 4, 180.0);
        put("campfire", 5, 64, 4, 180.0);
        put("oak_shelf", 7, 64, 4, 180.0);
        put("furnace", 9, 64, 4, 180.0);
        put("cherry_hanging_sign", -6, 64, 4, 180.0);
        put("redstone_lamp", 10, 64, 1, 180.0);
        put("redstone", 11, 64, 1, 180.0);
        put("redstone_torch", 12, 64, 1, 180.0);
        for (p, t) in [(IVec3::new(-2, 64, 4), ["你好，世界", "Hello sign", "第三行", "— 4 —"])] {
            interact::edit(w, lv, |e| e.write_sign(p, false, t.map(String::from)));
            if let Some(s) = lv.entities.get_mut(&p).and_then(|b| b.sign.as_mut()) {
                s.color[0] = 14;
            }
        }
        for (x, n) in [(5, "potato"), (7, "diamond_pickaxe")] {
            let p = IVec3::new(x, 64, 4);
            interact::edit(w, lv, |e| {
                for (i, s) in e.entity(p).items.iter_mut().enumerate() {
                    *s = inventory::Stack::named(if i == 1 { "stone" } else { n }, 1);
                }
            });
        }
        // 两个坑：水从高处流下来，岩浆一池
        let r = world::blocks::reg();
        let (water, lava) = (r.default_of("water").unwrap(), r.default_of("lava").unwrap());
        interact::edit(w, lv, |e| {
            for x in -8..-2 {
                for z in -6..0 {
                    for y in 61..64 {
                        e.set(IVec3::new(x, y, z), water);
                    }
                }
            }
            for x in 4..8 {
                for z in -6..-2 {
                    e.set(IVec3::new(x, 63, z), lava);
                }
            }
            e.set(IVec3::new(0, 68, -4), world::STONE);
            e.set(IVec3::new(0, 69, -4), water);
            e.set(IVec3::new(10, 80, -3), r.default_of("sand").unwrap());
            e.set(IVec3::new(12, 70, -3), r.default_of("anvil").unwrap());
            e.prime(IVec3::new(13, 64, -8), world::blocks::reg().default_of("tnt").unwrap_or(world::AIR), 200);
            e.set(IVec3::new(9, 64, 8), r.with(r.default_of("piston").unwrap(), "facing", "up"));
            e.set(IVec3::new(9, 65, 8), r.default_of("bricks").unwrap());
            e.set(IVec3::new(8, 64, 8), r.default_of("redstone_block").unwrap());
        });
    }

    /// 收登录和皮肤的后台结果，算出自己这一帧的外观。
    fn dress(&mut self) {
        if let Some(g) = self.gui.as_mut()
            && let Some(mp) = g.multiplayer.as_mut()
        {
            mp.poll();
            if let Some((host, port)) = mp.take_transfer() {
                Menu::transfer(g, &self.options, &host, port);
            } else if let Some(s) = mp.take_ready() {
                self.join_world(*s);
            }
        }
        let (Some(g), Some(w)) = (self.gui.as_mut(), self.wardrobe.as_mut()) else { return };
        let Some(login) = g.login.as_mut() else { return };
        login.poll();
        w.poll();
        let me = who(login);
        let skin = w.skin(&me, login.server(), false);
        self.camera.hands.look = w.look(&skin, self.options.model_part(options::CAPE));
        if let Some(i) = w.body(&skin).filter(|i| self.own_skin.as_ref().is_none_or(|o| !Arc::ptr_eq(o, i))) {
            guns::look::set_skin(&w.key(&skin), || gfx::ModelTexture { width: i.width, height: i.height, pixels: i.pixels.clone() });
            self.own_skin = Some(i);
        }
        let r = &self.camera.replica;
        // 他们开没开着披风还没有发过来，当成开着
        self.looks.clear();
        for o in r.entities.people.list().iter().filter_map(|p| r.chat.profiles.get(&p.uuid)) {
            let skin = w.skin(o, login.server(), true);
            self.looks.insert(o.id, w.look(&skin, true));
        }
        for p in w.take_uploads() {
            if let Some(r) = self.renderer.as_mut() {
                r.put_skin(p);
            }
        }
    }

    fn frame(&mut self, el: &Quit) {
        if !self.drawn(el) {
            return;
        }
        let used = self.latency.begin();
        self.dress();
        self.check_lost();
        let now = Instant::now();
        // 用相邻两帧开始时刻的间隔（包含画画面的时间），否则游戏时间会比真实时间慢。
        // 最多补 0.5 秒（物理每帧最多补跑 10 刻，和原版一样）。
        let dt = self.last_sim.map(|t| (now - t).as_secs_f32()).unwrap_or(0.0).min(0.5);
        if self.walk_start.is_some() {
            self.walk_max_dt = self.walk_max_dt.max(dt);
        }
        self.last_sim = Some(now);
        self.packs_play_frame(el);
        self.server_pack_frame();
        self.packs_frame();

        if let Ok(p) = self.panorama.try_recv()
            && let Some(Err(e)) = self.renderer.as_mut().map(|r| r.set_panorama(p))
        {
            eprintln!("标题画面的全景图传不上去：{e}");
        }
        self.spin = (self.spin + dt * 2.0 * self.options.panorama_speed).rem_euclid(360.0);
        self.music_acc = (self.music_acc + dt * 20.0).min(20.0);
        while self.music_acc >= 1.0 {
            self.music_acc -= 1.0;
            let now = match self.camera.game.player.mode {
                _ if !self.in_world => sound::Situation::Menu,
                GameMode::Creative => sound::Situation::Creative,
                _ => sound::Situation::Game,
            };
            self.fx.sounds.tick_music(now, self.options.music_frequency);
        }
        self.ui_play(el);
        self.options_play_frame(el);
        self.parity_play(el);
        self.beside_play();
        self.command_play_options(el);
        self.account_play(el);
        self.multiplayer_play(el);
        self.accept_play(el);
        self.ui_sync();
        self.ui_ticks(dt as f64);
        self.ui_sync();
        let hooks = self.live_hooks();
        let bus = modapi::client::event::ClientBus::of(&hooks);
        let modal = self.ui.modal();
        let mut scene = self.in_world.then(|| self.world_frame(el, now, dt));
        self.post_effects();
        self.page_frame(dt as f64);
        if let (Some((input, _)), Some(g), Some(r)) = (scene.as_mut(), self.gui.as_mut(), self.renderer.as_ref()) {
            // 改枪、打印机界面里立体的枪，标枪的瞄准画面
            let (w, h) = r.extent();
            let size = (w as f32 / g.scale as f32, h as f32 / g.scale as f32);
            let c = &self.camera;
            let mut paint = guns::look::Paint { f: std::mem::take(&mut input.models) };
            if let Some(mut p) = g.page.take() {
                p.draw_model(g, &c.game.inv, &mut paint, size, c.guns.now);
                g.page = Some(p);
            } else if c.camera_type == camera::CameraType::FirstPerson {
                guns::ui::scope(&c.guns, &mut paint, size, c.pt());
            }
            input.models = paint.f;
        }

        // 游戏界面：快捷栏 + 打开的物品栏。
        if self.in_world
            && self.map.wanted(&self.options.map, self.hide_gui)
            && let Some(Err(e)) = self.renderer.as_mut().map(|r| r.enable_map())
        {
            self.error = Some(format!("地图用的显存开不了：{e}"));
            el.exit();
            return;
        }
        let modes_key = self.modes_key_name();
        if let (Some((input, _)), Some(g)) = (scene.as_ref(), self.gui.as_mut()) {
            let (c, p) = (&self.camera, &self.camera.game.player);
            // 正面的第三人称视角转过身来看（`Camera.setup`）
            let (yaw, pitch) = if c.camera_type == camera::CameraType::ThirdFront { (p.y_rot + 180.0, -p.x_rot) } else { (p.y_rot, p.x_rot) };
            let cam = &input.camera;
            let eye = gui::bars::Eye { pos: cam.block.as_dvec3() + cam.frac.as_dvec3(), yaw, pitch, fov: cam.fov_y.to_degrees(), body: p.pos };
            g.bars.track(&c.game.mobs, eye, c.pt() as f64);
        }
        let gui_draw = match self.gui.as_mut() {
            Some(g) => {
                let mut map_tiles = Vec::new();
                let mut cv = gui::canvas::Canvas::new(g.scale as f32, g.atlas.white);
                g.icons.frame();
                if let Some(mut sc) = g.screen.take() {
                    sc.update(g, &mut Port::new(&mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod)));
                    g.screen = Some(sc);
                }
                let p = &self.camera.game.player;
                let creative = p.mode == GameMode::Creative;
                let spectator = p.mode == GameMode::Spectator;
                // 模组插了层、订阅了层事件时照完整的层顺序画（mod-client-events D6），下面各处不再画这些层
                let content = modapi::client::ClientContent::of(&hooks);
                let walk = self.in_world && gui::hudwalk::wanted(content, bus);
                let sleep = gui::hudwalk::Sleep { in_bed: self.camera.game.sleep.is_some(), timer: self.camera.game.sleep_timer, clock: (game::time::celestial_angle(self.camera.replica.level.clock.now()) * 64.0 + 0.5) as usize % 64 };
                if walk {
                    let first_person = self.camera.camera_type == camera::CameraType::FirstPerson;
                    let scoped = first_person && guns::ui::through_scope(&self.camera.guns);
                    let state = gui::hudwalk::HudState {
                        player: p,
                        inv: &self.camera.game.inv,
                        partial_tick: self.camera.pt(),
                        hidden: self.hide_gui,
                        scoped,
                        first_person,
                        no_hotbar: matches!(g.page, Some(guns::ui::Page::Parts(_))),
                        no_chat: g.screen.is_some() || g.page.is_some(),
                        ticks: self.camera.game.ticks,
                        sleep,
                    };
                    if !g.walk_hud(&mut cv, content, bus, &state)
                        && let Some((_, env)) = scene.as_mut()
                    {
                        gui::hudwalk::hide_crosshair(&mut env.attrs[11][3]);
                    }
                }
                if self.in_world && !walk && !spectator && self.camera.game.sleep.is_none() {
                    g.screen_effects(&mut cv, p, self.camera.camera_type == camera::CameraType::FirstPerson, self.hide_gui);
                }
                if self.in_world
                    && !sim::Blocks::open(&WorldEdit(&mut self.streamer, &self.lod), p.pos)
                    && let Some(l) = self.streamer.terrain().loading()
                {
                    let t = if l.offline {
                        "下载不了地形数据，请检查网络（会自动重试）".to_string()
                    } else {
                        format!("正在下载地形数据… 还有 {} 个文件", l.pending)
                    };
                    let (w, h) = g.size;
                    let tw = g.text_width(&t);
                    g.text(&mut cv, &t, ((w - tw) / 2.0).floor(), (h / 2.0 - 20.0).floor(), 0xFFFF_FFFF, true);
                }
                g.shift = self.shift;
                g.ctrl = self.ctrl;
                let scoped = self.camera.camera_type == camera::CameraType::FirstPerson && guns::ui::through_scope(&self.camera.guns);
                if self.in_world && !self.hide_gui && !scoped {
                    if g.screen.is_none()
                        && let Some(care) = self.camera.hive_care(&WorldView(&self.streamer))
                    {
                        g.hive_care(&mut cv, care);
                    }
                    if !walk {
                        g.draw_hud_layers(&mut cv, p, &self.camera.game.inv, content, self.camera.pt(), self.hide_gui);
                    }
                    if !spectator && g.screen.is_none() && g.page.is_none() {
                        let i = &self.camera.game.hands_on;
                        let aimed = self.camera.frame_hit(&WorldView(&self.streamer)).map(|h| h.pos);
                        home::wires::hud(g, &mut cv, &self.camera.replica.block_entities, interact::wrench(&self.camera.game.inv), i.wire, i.linking, aimed);
                        iewire::hud(g, &mut cv, self.camera.game.inv.selected_stack(), aimed, p.pos);
                        let shaking = i.eating.filter(|e| e.total() == interact::SHAKER).map(|e| (e.total() - e.left) as f32 + self.camera.pt());
                        let view = WorldView(&self.streamer);
                        let cup = aimed.filter(|q| sim::level::kind(sim::Blocks::block(&view, q.x, q.y, q.z)) == sim::level::Kind::KtShaker).and_then(|q| self.camera.replica.block_entities.get(q)).map(|b| b.items.as_slice());
                        tavern::hud(g, &mut cv, shaking, cup);
                        // 沉浸工程：指着方块的说明（锤子 / 螺丝刀 / 装液体的东西……）、电压表读数
                        if let Some(h) = self.camera.frame_hit(&WorldView(&self.streamer)) {
                            let id = sim::Blocks::block(&WorldView(&self.streamer), h.pos.x, h.pos.y, h.pos.z);
                            let face = world::blocks::DIR_VEC.iter().position(|v| glam::IVec3::from(*v) == h.normal).unwrap_or(2);
                            let held = self.camera.game.inv.selected_stack();
                            let lines = ieoverlay::block_lines(g, &self.camera.replica.block_entities, h.pos, id, face, h.point - h.pos.as_dvec3(), held);
                            ieoverlay::draw(g, &mut cv, &lines);
                            if held.is_some_and(|s| s.name() == "voltmeter") {
                                let v = interact::edit(&mut WorldEdit(&mut self.streamer, &self.lod), &mut self.camera.game.lv, |e| ieoverlay::Volt { energy: Some(e.fe_stored(h.pos)), redstone: e.voltmeter_redstone(h.pos) });
                                let lines = ieoverlay::volt_lines(g, &v);
                                ieoverlay::draw(g, &mut cv, &lines);
                            }
                        }
                    }
                    if !walk && !matches!(g.page, Some(guns::ui::Page::Parts(_))) {
                        g.contextual(&mut cv, p);
                        g.hud_boss_bars(&mut cv);
                        g.hud_sidebar(&mut cv);
                        g.hud(&mut cv, &self.camera.game.inv, creative, spectator, self.camera.pt());
                        g.hud_titles(&mut cv, self.camera.pt());
                    }
                    if !spectator && g.screen.is_none() {
                        effortless::draw::hud(g, &mut cv, &self.camera.eff, self.camera.pt());
                    }
                    if !walk && g.screen.is_none() && g.page.is_none() {
                        let mut chat = std::mem::take(&mut g.chat);
                        chat.draw(g, &mut cv, self.camera.game.ticks, self.camera.pt());
                        g.chat = chat;
                    }
                    if !spectator && g.page.is_none() && g.screen.is_none() {
                        let top = if self.show_fps { 14.0 } else { 4.0 };
                        curio::hud(g, &mut cv, &self.camera.game, self.camera.replica.level.clock.now(), &mut self.maps, &self.camera.replica.maps, top);
                    }
                    if !spectator && g.page.is_none() {
                        let view = WorldView(&self.streamer);
                        let usable = |p: glam::IVec3| guns::ui::usable(sim::Blocks::block(&view, p.x, p.y, p.z));
                        let aims = self.camera.guns.armed(&self.camera.game.inv) && g.screen.is_none() && self.camera.frame_hit(&view).is_some_and(|h| usable(h.pos));
                        let key = aims.then(|| options::bind_name(self.options.bind(Act::Interact), &|k| g.tr(k)));
                        guns::ui::hud(&self.camera.guns, g, &mut cv, &self.camera.game.inv, key.as_deref());
                    }
                }
                if self.in_world {
                    let mut s = map::Scene {
                        pos: p.pos_at(self.camera.pt() as f64),
                        yaw: p.y_rot,
                        creative,
                        dt,
                        config: &mut self.options.map,
                        camera: scene.as_ref().map(|s| &s.0.camera).filter(|_| g.screen.is_none() && g.page.is_none()),
                        busy: self.load_done.is_none(),
                    };
                    map_tiles = self.map.draw(g, &mut cv, &mut s, &mut self.streamer, &self.pools, self.hide_gui || scoped || g.page.is_some());
                }
                if self.in_world && !walk {
                    g.sleep_overlay(&mut cv, sleep);
                }
                // 界面画之前、之后的事件（mod-client-events D3）：不画的（被取消、被模组界面盖住）画完把顶点截掉
                let pt = self.camera.pt();
                let under = self.menu.is_none() && !modal;
                let hide = modal || under && self.ui.render_pre(bus, g, &mut cv, pt);
                let mark = cv.verts.len();
                if let Some(d) = g.death.take() {
                    d.draw(g, &mut cv);
                    g.death = Some(d);
                }
                if let Some(mut m) = g.modes.take() {
                    m.draw(g, &mut cv, &modes_key);
                    g.modes = Some(m);
                }
                if let Some(mut s) = g.sign.take() {
                    s.draw(g, &mut cv);
                    g.sign = Some(s);
                }
                if let Some(mut s) = g.page.take() {
                    let at = match &s {
                        guns::ui::Page::Print(p) => self.camera.guns.printers.at(p.pos),
                        _ => None,
                    };
                    if let guns::ui::Page::Pack(p) = &mut s {
                        p.draw(g, &mut cv, &self.camera.game.inv, &self.camera.game.lv);
                    }
                    s.draw(g, &mut cv, &self.camera.game.inv, self.camera.guns.now, at);
                    g.page = Some(s);
                }
                if let Some(mut sc) = g.screen.take() {
                    let mut pv = g.preview.take();
                    let held = self.camera.game.inv.selected_stack().map(|s| s.id);
                    let gear = self.camera.gear();
                    if let (Some([x0, y0, x1, y1]), Some(herd)) = (sc.hen(), &self.herd) {
                        // 鸡笼里的鸡跟着鼠标转
                        let (w, h) = (((x1 - x0) * g.scale as f32) as u32, ((y1 - y0) * g.scale as f32) as u32);
                        let look = [((x0 + x1) / 2.0 - g.mouse.0) / 40.0, ((y0 + y1) / 2.0 - g.mouse.1) / 40.0].map(f32::atan);
                        g.hen(w, h, herd.portrait(w, h, g.scale as f32, look));
                    }
                    let mut jei = g.jei.take().unwrap_or_else(|| gui::jei::Jei::new(self.options.jei.clone()));
                    jei.creative = self.camera.game.player.mode == GameMode::Creative;
                    g.partial = self.camera.pt();
                    sc.draw(g, &mut cv, &self.camera.game, &mut jei, &mut |g2, c, rect, size, mouse| {
                        if let Some(pp) = pv.as_mut() {
                            pp.draw(g2, c, rect, size, mouse, p, held, gear, self.wardrobe.as_ref());
                        }
                    });
                    let mouse = g.mouse;
                    gui::modscreen::render(content, &sc, &mut gui::modgfx::ModGfx::new(g, &mut cv), mouse);
                    g.jei = Some(jei);
                    g.preview = pv;
                    g.screen = Some(sc);
                }
                if hide {
                    cv.verts.truncate(mark);
                } else if under {
                    self.ui.draw(g, &mut cv, self.in_world, pt);
                }
                if under {
                    self.ui.render_post(bus, g, &mut cv, pt);
                }
                let mut out = gfx::GuiDraw::default();
                if let Some(m) = self.menu.as_mut() {
                    m.draw_behind(g, &mut cv);
                }
                if modal || self.menu.is_some() {
                    out.behind = cv.verts.len() as u32;
                    out.backdrop = Some(gfx::Backdrop {
                        panorama: (!self.in_world).then_some([10.0, -self.spin]),
                        blur: if modal || self.menu.as_ref().is_some_and(|m| m.blurred()) { self.options.blur as f32 } else { 0.0 },
                    });
                    if !self.ui.render_pre(bus, g, &mut cv, pt) {
                        if let Some(m) = self.menu.as_mut().filter(|_| !modal) {
                            m.draw(g, &mut cv, &self.options);
                        }
                        self.ui.draw(g, &mut cv, self.in_world, pt);
                    }
                    self.ui.render_post(bus, g, &mut cv, pt);
                }
                if self.in_world && !self.hide_gui {
                    g.draw_toasts(&mut cv);
                }
                if self.swap.busy() {
                    // 原版是盖住全屏的载入画面；这里在后台装，只写一行
                    let t = "正在换资源包……";
                    let (x, y) = ((g.size.0 / 2.0).floor(), g.size.1 - 46.0);
                    let half = (g.text_width(t) / 2.0).ceil();
                    cv.fill(x - half - 3.0, y - 3.0, x + half + 3.0, y + 11.0, 0xC000_0000);
                    g.text(&mut cv, t, x - half, y, 0xFFFF_FFFF, true);
                }
                if self.show_fps && self.in_world {
                    // 原版 F3 的样子：灰底、浅色字、不带阴影
                    let t = format!("{:.0} fps   显卡 {:.1} 毫秒", self.fps_shown, self.gpu_shown);
                    let w = g.text_width(&t);
                    cv.fill(1.0, 1.0, w + 3.0, 10.0 + 1.0, 0x9050_5050);
                    g.text(&mut cv, &t, 2.0, 2.0, 0xFFE0_E0E0, false);
                }
                (out.verts, out.uploads, out.map) = (cv.verts, g.atlas.take_uploads(), map_tiles);
                out
            }
            None => gfx::GuiDraw::default(),
        };

        self.page_shot();
        let steering = late::steering(scene.is_some(), self.grabbed || self.args.test_mouse, self.menu.is_some() || self.screen_open());
        let aim = steering.then(|| self.camera.aim(self.moved)).flatten();
        let Some(renderer) = self.renderer.as_mut() else { return };
        // 在菜单里也接着编光影包（在世界里的在 stream 那边换）
        if scene.is_none() && self.packs.poll(renderer, false) {
            self.streamer.remesh();
        }
        // 光影面板：它直接改渲染线程那边的光影模块，所以在那边画（render-thread D6）。
        let ui = match (self.panel_open, self.egui_state.as_mut(), self.window.as_ref()) {
            (true, Some(state), Some(window)) => {
                let raw = state.take_egui_input(window);
                let stats = panel::Stats { fps: self.fps_shown, gpu_ms: self.gpu_shown };
                // 抄过去，画完抄回来
                let (ctx, mut time, mut weather) = (self.egui_ctx.clone(), self.camera.game.time.clone(), self.camera.game.lv.weather.clone()); // 面板改权威的那一份
                let (mut pst, mut bob) = (std::mem::take(&mut self.panel), self.options.bob_view);
                let drawn = renderer.post(move |post| {
                    let out = ctx.run_ui(raw, |ui| panel::draw(ui, post, &mut time, &mut weather, &mut bob, &stats, &mut pst, &paths::presets()));
                    let primitives = ctx.tessellate(out.shapes, out.pixels_per_point);
                    let ui = gfx::UiFrame { primitives, textures: out.textures_delta, pixels_per_point: out.pixels_per_point };
                    (ui, out.platform_output, time, weather, pst, bob)
                });
                // 渲染线程停了：原因在下一帧开头报
                let Ok((ui, platform, time, weather, pst, bob)) = drawn else { return };
                (self.camera.game.time, self.camera.game.lv.weather, self.panel) = (time, weather, pst); // 面板改权威的那一份
                if bob != std::mem::replace(&mut self.options.bob_view, bob) {
                    self.camera.apply_options(&self.options);
                    if !self.automated {
                        self.options.save();
                    }
                }
                state.handle_platform_output(window, platform);
                Some(ui)
            }
            _ => None,
        };
        renderer.send(painter::Packet { scene, gui: gui_draw, ui, input: used, aim }, std::mem::take(&mut self.pending));
    }

    /// 世界里开着什么界面（菜单另算）。
    fn screen_open(&self) -> bool {
        self.ui.modal() || self.map.screen.is_some() || self.gui.as_ref().is_some_and(|g| g.screen.is_some() || g.sign.is_some() || g.page.is_some() || g.death.is_some() || g.modes.is_some())
    }

    /// 渲染线程还没取走上一包时先不做下一帧（出错停了的要做，好报出来）。
    fn can_draw(&self) -> bool {
        self.renderer.as_ref().is_none_or(|r| r.ready() || r.fault().is_some())
    }

    /// 上次以后画完的帧和截图。返回假是该退出了。
    fn drawn(&mut self, el: &Quit) -> bool {
        let Some(renderer) = self.renderer.as_mut() else { return true };
        if let Some(e) = renderer.fault() {
            self.error = Some(format!("渲染失败：{e}"));
            el.exit();
            return false;
        }
        renderer.sync();
        let done = renderer.done();
        let mut shot = renderer.take_shot();
        if let Some(p) = self.packs_play.as_mut().filter(|p| p.takes())
            && let Some(s) = shot.take()
        {
            p.take(s);
        }
        if let Some(shot) = shot {
            if self.args.ui_test.is_some()
                && let Some(out) = &self.args.out
            {
                if let Err(e) = write_shot(out, &shot) {
                    eprintln!("截图没存上：{e}");
                    std::process::exit(1);
                }
                if self.beside_play.as_ref().is_some_and(|p| p.errors > 0) {
                    self.end_session();
                    beside_play::clean();
                    std::process::exit(1);
                }
                // 窗户试玩出过错：截图照样留着给人看，直接以退出码 1 退出（不走退出时的存档）
                if self.win_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.ent_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.eat_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.effects_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.be_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.fluid_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.action_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.ai_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.inter_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.cmd_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.ui_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.parity_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.account_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.multiplayer_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.bridge_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.worldgen_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.terrain_play.as_ref().is_some_and(|p| p.errors > 0)
                    || !self.terrain_view_ok()
                    || !self.structure_view_ok()
                    || !self.commands_terrain_ok()
                    || !self.roofs_ok(&shot)
                    || self.shader_switch.as_ref().is_some_and(|p| p.errors > 0)
                    || self.options_play.as_ref().is_some_and(|p| p.errors > 0)
                    || self.packs_play.as_ref().is_some_and(|p| p.errors > 0)
                    || !self.shader_view_ok(&shot)
                {
                    std::process::exit(1);
                }
                el.exit();
                return false;
            }
            let (path, name) = new_shot_path();
            if let Some(g) = &mut self.gui {
                g.message = (g.tr("screenshot.success").replace("%s", &name), 60);
            }
            std::thread::spawn(move || {
                if let Err(e) = write_shot(&path, &shot) {
                    eprintln!("截图没存上：{e}");
                }
            });
        }
        for d in done.into_iter().filter(|d| d.presented) {
            if !self.presented(el, d) {
                return false;
            }
        }
        true
    }

    /// 一帧提交了：启动、加载、跑分的计时和标题栏。返回假是该退出了。
    fn presented(&mut self, el: &Quit, done: painter::Done) -> bool {
        let (now, st) = (done.at, done.stats);
        self.latency.submitted(done.input, now, matches!(self.bench, BenchPhase::Measuring(_)));

        if self.first_present.is_none() {
            self.first_present = Some(now);
            self.startup_ms = (now - self.process_start).as_secs_f32() * 1000.0;
            println!("启动到第一帧：{:.1} ms", self.startup_ms);
        }
        // 刚进世界时，这里还会轮到进去之前发走的菜单画面
        if !self.in_world || !done.world {
            self.title_bar(now, None);
            return true;
        }
        if let Some((open_ms, opened)) = self.enter.take() {
            // 菜单里点进去时渲染器早就绪，就是"从开始打开到第一帧"；直接进世界时不算建窗口、建渲染器的时间
            let from = self.ready_at.map_or(opened, |r| r.max(opened));
            self.enter_ms = open_ms + (now - from).as_secs_f32() * 1000.0;
            println!("进世界：{:.1} ms（打开 {open_ms:.1} ms）", self.enter_ms);
        }
        let from = *self.load_from.get_or_insert(now);
        if self.load_done.is_none() && self.streamer.settled() && (self.far_levels() == 0 || self.lod.settled()) && self.meshes_landed() {
            let ms = (now - from).as_secs_f32() * 1000.0;
            self.load_done = Some(ms);
            println!(
                "视距 {} + 远景 {} 级（最远 {:.0} 格）加载完成：{:.0} ms，{} 个区段，{:.1} M 个面（{:.0} MB）",
                self.view,
                self.lod_levels,
                self.lod_reach(),
                ms,
                st.resident_sections,
                st.resident_faces as f64 / 1e6,
                st.resident_faces as f64 * 8.0 / 1048576.0
            );
            if let Some(n) = self.args.phys_ships {
                // 船放在相机脚下的水面上，或者相机上方 20 格（落下来）。
                let p = self.camera.game.player.pos;
                let (x, z) = (p.x.floor() as i32, p.z.floor() as i32);
                let water = self.streamer.height().ys().rev().find(|&y| self.streamer.block(x, y, z).is_some_and(|b| world::reg().state(b).water()));
                let y = match water {
                    Some(w) if self.args.phys_sea => w as f64 + 1.0,
                    _ => p.y + 20.0,
                };
                self.ships.spawn_test(n, p, y);
                self.ship_bench = Some((now, n));
            } else if self.args.bench.is_some() {
                self.bench = BenchPhase::Measuring(now);
                self.stats.clear();
                self.renderer.as_mut().unwrap().clear_stages();
            }
        }
        // 放了船的基准：所有船都出好网格、再过 5 秒（落定）才开始测。
        if let Some((at, n)) = self.ship_bench
            && self.ships.meshed() >= n
            && now.duration_since(at).as_secs_f32() > 5.0
            && self.meshes_landed()
        {
            self.ship_bench = None;
            println!("船：{n} 艘都出好网格（{:.1} 秒）", now.duration_since(at).as_secs_f32());
            if self.args.bench.is_some() {
                self.bench = BenchPhase::Measuring(now);
                self.stats.clear();
                self.renderer.as_mut().unwrap().clear_stages();
            }
        }

        let measuring = matches!(self.bench, BenchPhase::Measuring(_)) || self.args.bench.is_none();
        if measuring && let Some(prev) = self.last_frame {
            self.stats.push_frame((now - prev).as_secs_f32() * 1000.0);
            if let Some(g) = done.gpu_ms {
                self.stats.push_gpu(g);
            }
            let a = &mut self.turn_acc;
            a.0 += (st.draws_phase1 + st.draws_phase2) as f64;
            a.1 += (st.faces_phase1 + st.faces_phase2) as f64;
            a.2 += st.in_frustum as f64;
            a.3 += st.occluded as f64;
            a.4 = a.4.max(st.draws_phase2);
            a.5 += 1;
        }
        self.last_frame = Some(now);

        self.gpu_shown = done.gpu_ms.unwrap_or(self.gpu_shown);
        self.title_bar(now, Some(st));

        if let (Some(secs), BenchPhase::Measuring(since)) = (self.args.bench, &self.bench)
            && (now - *since).as_secs_f32() >= secs
        {
            self.finish_bench(secs, st);
            self.bench = BenchPhase::Done;
            el.exit();
            return false;
        }
        true
    }

    /// 每半秒更新一次窗口标题。st = None：在标题画面。
    fn title_bar(&mut self, now: Instant, st: Option<gfx::TerrainStats>) {
        self.title_frames += 1;
        let since = (now - self.title_timer).as_secs_f32();
        if since < 0.5 {
            return;
        }
        self.fps_shown = self.title_frames as f32 / since;
        let p = self.camera.game.player.pos;
        let text = match st {
            None => format!("{} — {:.0} fps", self.options.game_title, self.fps_shown),
            Some(st) => format!(
                "{} — {:.0} fps | {} | {:.1} {:.1} {:.1} | 区段 {} | 绘制 {}+{} | 面 {:.2}M | 视锥内 {} 被遮挡 {} | 遮挡剔除{}{}{}",
                self.options.game_title,
                self.fps_shown,
                self.status(),
                p.x,
                p.y,
                p.z,
                st.resident_sections,
                st.draws_phase1,
                st.draws_phase2,
                (st.faces_phase1 + st.faces_phase2) as f32 / 1e6,
                st.in_frustum,
                st.occluded,
                if self.occlusion { "开" } else { "关" },
                if self.frozen_cull.is_some() { " | 剔除已冻结" } else { "" },
                if self.load_done.is_none() { " | 加载中" } else { "" },
            ),
        };
        if let Some(w) = &self.window {
            w.set_title(&text);
        }
        self.title_frames = 0;
        self.title_timer = now;
    }

    fn finish_bench(&mut self, secs: f32, st: gfx::TerrainStats) {
        if let Some(Ok((stages, modules))) = self.renderer.as_mut().map(|r| r.timings()) {
            let v: Vec<String> = modules.iter().map(|(name, ms)| format!("{name} {ms:.2}")).collect();
            println!("光影模块 GPU ms：{}", v.join(" | "));
            let v: Vec<String> = gfx::STAGES.iter().zip(stages).map(|(n, t)| format!("{n} {t:.2}")).collect();
            println!("分段 GPU ms：{}", v.join(" | "));
        }
        let r = self.renderer.as_ref().unwrap();
        let summary = self.stats.summary();
        let a = self.turn_acc;
        let n = a.5.max(1) as f64;
        let unix_time = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let report = BenchReport {
            unix_time,
            gpu: r.info.gpu.clone(),
            driver: r.info.driver.clone(),
            present_mode: r.info.present_mode.clone(),
            resolution: r.extent(),
            view_distance: self.view,
            lod_levels: self.lod_levels,
            lod_reach_blocks: self.lod_reach(),
            lod_tiles: self.lod.tile_count(),
            occlusion: self.occlusion,
            startup_ms: self.startup_ms,
            enter_ms: self.enter_ms,
            load_ms: self.load_done.unwrap_or(0.0),
            resident_sections: st.resident_sections,
            resident_faces: st.resident_faces,
            face_memory_mb: st.resident_faces as f32 * 8.0 / 1048576.0,
            measured_s: secs,
            topology: self.topo.clone(),
            summary,
            turning: TurnStats {
                avg_draws: (a.0 / n) as f32,
                avg_faces_drawn: (a.1 / n) as f32,
                avg_in_frustum: (a.2 / n) as f32,
                avg_occluded: (a.3 / n) as f32,
                max_phase2_draws: a.4,
            },
            ships: self.ships.stats().0,
            phys_step_ms: self.ships.stats().1,
            latency: self.latency.report(),
        };
        let l = &report.latency;
        println!("鼠标到提交 ms：{} 帧，中位数 {:.2}，p99 {:.2}；主线程每帧忙 ms：平均 {:.2}，p99 {:.2}", l.input.samples, l.input.p50, l.input.p99, l.main_busy.avg, l.main_busy.p99);
        println!("船：{} 艘，物理每步 {:.2} ms", report.ships, report.phys_step_ms);
        let path = self.args.out.clone().unwrap_or_else(|| paths::bench().join(format!("{unix_time}.json")));
        println!("{summary}");
        println!(
            "转视角期间平均：绘制命令 {:.0}，画了 {:.2}M 个面，视锥内 {:.0} 个区段，其中被遮挡 {:.0}；单帧第二遍补画最多 {}",
            report.turning.avg_draws,
            report.turning.avg_faces_drawn / 1e6,
            report.turning.avg_in_frustum,
            report.turning.avg_occluded,
            report.turning.max_phase2_draws
        );
        match profile::write_report(&path, &report) {
            Ok(()) => println!("报告：{}", path.display()),
            Err(e) => eprintln!("写报告失败：{e}"),
        }
    }

    /// 存档：只把引用交给后台线程，磁盘由它写。
    fn save_world(&mut self) {
        let Some(sv) = self.save.as_mut() else { return };
        self.last_save = Instant::now();
        let info = session::Info { name: &self.world_name, seed: self.seed, bare: &self.bare };
        session::save(sv, &mut self.streamer, &self.lod, &mut self.camera, info);
    }

    fn status(&self) -> String {
        let p = &self.camera.game.player;
        let mode = match p.mode {
            GameMode::Survival => "生存",
            GameMode::Creative => "创造",
            GameMode::Spectator => "旁观",
        };
        let mut s = mode.to_string();
        if self.save.as_ref().is_some_and(|x| x.error) {
            s = format!("【存档失败】{s}");
        }
        let inv = &self.camera.game.inv;
        let held = inv.selected_stack().zip(self.gui.as_ref()).map_or("空".into(), |(st, g)| g.item_name(st.id));
        s += &format!("·{}号 {}", inv.selected + 1, held);
        if p.flying {
            s += "·飞行";
        }
        if p.sprinting {
            s += "·疾跑";
        }
        if p.is_crawling_pose() {
            s += "·趴下";
        } else if p.crouching {
            s += "·潜行";
        }
        if self.camera.game.client.opts.auto_jump {
            s += "·自动跳";
        }
        s
    }

    /// 远景画到多远（格），没有远景是 0。
    fn lod_reach(&self) -> f32 {
        if self.far_levels() == 0 { 0.0 } else { world::lod::radius(self.lod.base, self.lod_levels) }
    }

    /// 远景画几级。连着别的服务器、手里什么地形也没有时没有远景（openspec 变更 remote-far、remote-sketch）。
    fn far_levels(&self) -> u32 {
        // 单人的服务端在自己的线程上：地形一开始就有
        let waiting = self.in_world && self.camera.remote() && self.camera.local.beside.is_none() && !self.far.ready();
        if waiting { 0 } else { self.lod_levels }
    }

    /// 进入一个世界。loaded = None：不读写存档（基准、自测）。
    /// 地形建不出来时说明原因，留在原来的画面。
    fn start_world(&mut self, loaded: Option<save::Loaded>, new: Option<NewWorld>, dir: &str) -> Result<(), String> {
        self.map.reset(loaded.is_some().then(|| paths::saves().join(dir)).as_deref());
        let root = paths::saves();
        let (preset, settings) = self.args.world();
        let cfg = session::Config {
            root: &root,
            view: self.view,
            lod_levels: self.lod_levels,
            pools: self.pools.clone(),
            options: &self.options,
            seed: self.args.seed,
            preset,
            settings,
            bench: self.args.bench.is_some(),
            eye: self.args.eye,
            start: self.args.start,
            time: self.args.time,
            hooks: hooks::shared(),
        };
        let o = session::open(&cfg, loaded, new.as_ref(), dir)?;
        self.enter_world(o)?;
        if new.is_some() {
            self.save_world(); // 马上落盘，世界列表里才看得到
        }
        Ok(())
    }

    /// 进服务器的世界（openspec 变更 remote-world）：地形、区块都等它发，这边不生成、不存档。
    fn start_remote(&mut self, s: multiplayer::connect::RemoteSession) -> Result<(), String> {
        let height = s.replica.chunk.height().ok_or("服务器没说世界多高")?;
        let view = self.view.min(s.replica.chunk.radius.max(2));
        let mut o = self.shadow_world(view)?;
        o.terrain = Arc::new(world::terrain_gen::Terrain::elsewhere(height)?);
        o.streamer = Streamer::receiver(o.terrain.clone(), view, self.pools.clone());
        let mut replica = s.replica;
        replica.generator.pools = Some(self.pools.clone());
        o.camera.join(s.connection, replica);
        self.map.reset(None);
        self.enter_world(o)
    }

    /// 世界在服务端那边时，这边占位的：不读写存档，地形、区块由调用的人换上。
    pub(crate) fn shadow_world(&self, view: i32) -> Result<session::Opened, String> {
        let root = paths::saves();
        let cfg = session::Config {
            root: &root,
            view,
            lod_levels: 0,
            pools: self.pools.clone(),
            options: &self.options,
            seed: 0,
            preset: "minecraft:flat",
            settings: None,
            bench: false,
            eye: 0.0,
            start: None,
            time: None,
            hooks: hooks::shared(),
        };
        session::open(&cfg, None, None, "")
    }

    /// 换成打开好的这个世界。
    fn enter_world(&mut self, o: session::Opened) -> Result<(), String> {
        self.light_window = 0;
        self.maps.forget();
        if let Some(g) = self.gui.as_mut() {
            g.forget_tips();
        }
        self.fx.reset();
        let sv = o.save;
        (self.seed, self.world_name, self.bare) = (o.seed, o.name, o.bare);
        self.tint = tint::ClimateTint::new(&o.terrain);
        (self.streamer, self.lod, self.far) = (o.streamer, o.lod, far::Far::default());
        self.streamer.wired = true; // 见 deliver_chunks
        // 面板上的倍速换世界不变
        let speed = self.camera.game.time.speed; // 权威的那一份
        self.camera = o.camera;
        if !self.camera.remote() {
            if let Some(login) = self.gui.as_ref().and_then(|g| g.login.as_ref()).filter(|l| l.account().is_some()) {
                self.camera.set_me(who(login))?;
            }
            self.camera.set_lan(self.lan_options(), o.recipe);
        }
        (self.camera.game.time.speed, self.camera.game.time.paused) = (speed, self.args.time.is_some()); // 权威的那一份
        if let Some(g) = self.gui.as_mut() {
            g.chat.clear();
            g.titles = Default::default();
            g.sidebar = Default::default();
            g.toasts.clear();
            g.bars = Default::default();
            self.camera.game.cmd.words = g.words();
        }
        self.flicker.1 = i64::MIN;
        self.frozen_cull = None;
        (self.load_done, self.load_from) = (None, None);
        (self.save, self.last_save) = (sv, Instant::now());
        self.in_world = true;
        self.menu = None;
        Ok(())
    }

    /// 连上了，开世界要的也到了。
    fn join_world(&mut self, s: multiplayer::connect::RemoteSession) {
        let t = Instant::now();
        let connection = s.connection.handle().clone();
        match self.start_remote(s) {
            Ok(()) => {
                self.enter = Some((t.elapsed().as_secs_f32() * 1000.0, Instant::now()));
                self.set_grab(true);
                self.hold_pressed();
            }
            Err(e) => {
                let why = protocol::Component::literal(e);
                connection.disconnect(why.clone());
                if let Some(mp) = self.gui.as_mut().and_then(|g| g.multiplayer.as_mut()) {
                    (mp.link, mp.playing) = (multiplayer::Link::Failed(multiplayer::connect::Failure::lost(why)), false);
                }
            }
        }
    }

    /// 每帧一次：服务器断开了就回菜单说原因，叫换服务器就换过去。
    fn check_lost(&mut self) {
        if !self.in_world || !self.camera.remote() {
            return;
        }
        // 叫完换过去就断开的，照换
        if let (Some((host, port)), Some(g)) = (self.camera.replica.transfer.take(), self.gui.as_mut()) {
            self.camera.leave_server();
            Menu::transfer(g, &self.options, &host, port);
            return self.close_world();
        }
        let Some(why) = self.camera.replica.lost.take() else { return };
        // 单人的服务端出错停了：它能存的已经存了，回标题画面说原因
        if self.camera.local.beside.is_some() {
            self.close_world();
            self.set_grab(false);
            let (title, why) = self.gui.as_ref().map(|g| (g.tr("disconnect.lost"), multiplayer::text(&why, &|k| g.tr(k)))).unwrap_or_default();
            if let Some(m) = self.menu.as_mut() {
                m.say(title, why);
            }
            return;
        }
        if let Some(mp) = self.gui.as_mut().and_then(|g| g.multiplayer.as_mut()) {
            mp.link = multiplayer::Link::Failed(multiplayer::connect::Failure::lost(why));
        }
        self.close_world();
    }

    /// 这个世界对局域网开放时用的。房主登录了账号，来客也要在同一个账号服务器登录过。
    pub(crate) fn lan_options(&self) -> server::LanOptions {
        let login = self.gui.as_ref().and_then(|g| g.login.as_ref());
        let owner = login.map_or_else(|| protocol::GameProfile::offline(sim::hooks::command::PLAYER_NAME), who);
        let mut o = server::LanOptions::new(owner, self.world_name.clone());
        o.mods = hooks::shared();
        o.verifier = login.and_then(|l| l.account()).map(|a| Arc::new(account::AccountServer::new(a.root())) as _);
        if self.automated {
            // 自动跑的不往局域网上发，也不开给别的机器；9 号端口照惯例没人听
            (o.ip, o.announce) = (std::net::Ipv4Addr::LOCALHOST.into(), (std::net::Ipv4Addr::LOCALHOST, 9).into());
        }
        o
    }

    /// 从菜单打开 saves 里的世界。打不开就说明原因，留在菜单。
    fn open_world(&mut self, dir: &str, new: Option<NewWorld>) {
        let t = Instant::now();
        let ready = new.as_ref().map_or(Ok(()), session::check_new);
        let opened = if self.args.server_thread {
            ready.and_then(|_| self.start_beside(new.as_ref(), Some(dir)))
        } else {
            ready.and_then(|_| save::open(&paths::saves(), dir)).and_then(|l| self.start_world(Some(l), new, dir))
        };
        match opened {
            Ok(()) => {
                self.enter = Some((t.elapsed().as_secs_f32() * 1000.0, Instant::now()));
                self.set_grab(true);
                self.hold_pressed();
            }
            Err(e) => {
                let t = self.gui.as_ref().map(|g| g.tr("selectWorld.unable_to_load")).unwrap_or_default();
                if let Some(m) = self.menu.as_mut() {
                    m.say(t, e);
                }
            }
        }
    }

    /// 局域网来客进出世界，离开的写他的存档（openspec 变更 lan-guests）。
    fn admit(&mut self) {
        let view = guest_view(&self.streamer);
        self.camera.admit(self.save.as_mut(), &mut WorldEdit(&mut self.streamer, &self.lod), view);
    }

    /// 关闭世界里不依赖窗口的部分：最后一次保存，等后台写完（回到标题和退出游戏都走这里）。
    fn end_session(&mut self) {
        if !self.in_world {
            return;
        }
        // 服务端在自己的线程上：来客由它断开，存好了才回来
        if let Some(b) = self.camera.local.beside.take() {
            return b.close();
        }
        // 服务器的世界由它存
        if self.camera.remote() {
            return self.camera.leave_server();
        }
        // 先让来客知道，再慢慢存盘
        self.camera.game.unpublish();
        // 来客走了：关掉他开着的容器，存他的文件
        self.camera.local.receive(&mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod));
        self.admit();
        let info = session::Info { name: &self.world_name, seed: self.seed, bare: &self.bare };
        session::close(&mut self.save, &mut self.streamer, &self.lod, &mut self.camera, info);
    }

    /// 存好并退出世界，回标题画面。
    fn close_world(&mut self) {
        self.map.close();
        self.map.reset(None);
        // 别人的服务器；单人的服务端在自己的线程上时，退出来和以前一样回标题画面
        let remote = self.camera.remote() && self.camera.local.beside.is_none();
        self.end_session();
        let old = (
            std::mem::replace(&mut self.streamer, Streamer::new(Arc::new(world::terrain_gen::Terrain::flat()), self.view, self.pools.clone())),
            std::mem::replace(&mut self.lod, LodStreamer::new(Arc::new(world::terrain_gen::Terrain::flat()), ((self.view - 1) * 16) as f32, self.lod_levels, self.pools.clone())),
            std::mem::take(&mut self.pending),
            std::mem::take(&mut self.camera.replica.chunk),
        );
        std::thread::spawn(move || drop(old)); // 几百 MB，放到后台慢慢还
        self.linger.clear();
        self.last_col = (i32::MIN, 0);
        if let Some(r) = self.renderer.as_mut() {
            r.clear_world();
        }
        self.glass.clear();
        self.ships.reset();
        self.fx.reset();
        self.in_world = false;
        self.panel_open = false;
        if let Some(g) = self.gui.as_mut() {
            (g.sign, g.page, g.screen, g.death, g.modes) = (None, None, None, None, None);
        }
        self.menu = self.gui.as_mut().map(|g| match (remote, &mut g.multiplayer) {
            (true, Some(mp)) => {
                mp.playing = false;
                Menu::left_server(g, &self.options)
            }
            _ => Menu::title(g, &self.options, false),
        });
        if remote {
            self.set_grab(false);
        }
    }

    /// 打开暂停菜单。
    fn pause(&mut self) {
        let mut m = Menu::pause();
        m.library = self.camera.game.cmd.engine.dialogs().clone();
        self.menu = Some(m);
        self.fx.sounds.end_loops();
        self.camera.release_all();
        self.set_grab(false);
        self.center_mouse();
    }

    /// 打开世界地图。
    fn open_map(&mut self) -> Option<&mut map::screen::Screen> {
        let g = self.gui.as_ref().filter(|g| g.screen.is_none() && g.sign.is_none() && g.page.is_none() && g.death.is_none())?;
        let w = g.size.0 * g.scale as f32;
        self.map.open(self.camera.game.player.pos, w);
        self.camera.release_all();
        self.set_grab(false);
        self.center_mouse();
        self.update_cursor();
        self.map.screen.as_mut()
    }

    fn close_map(&mut self) {
        self.map.close();
        self.save_options();
        self.update_cursor();
        self.set_grab(true);
        self.hold_pressed();
    }

    /// 世界地图的输入。返回 true = 用掉了。
    fn map_input(&mut self, event: &WindowEvent) -> bool {
        use map::screen::{Cmd, In};
        let (Some(g), Some(s)) = (self.gui.as_mut(), self.map.screen.as_ref()) else { return false };
        let mut paste = || self.egui_state.as_mut().and_then(|s| s.clipboard_text());
        let e = match event {
            WindowEvent::CursorMoved { position, .. } => {
                g.mouse = (position.x as f32 / g.scale as f32, position.y as f32 / g.scale as f32);
                In::Move
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = mouse_number(*button);
                if *state == ElementState::Pressed { In::Down(b) } else { In::Up }
            }
            WindowEvent::MouseWheel { delta, .. } => In::Wheel(wheel(&self.options, delta)),
            WindowEvent::KeyboardInput { event: k, .. } => {
                let PhysicalKey::Code(code) = k.physical_key else { return true };
                if k.state != ElementState::Pressed || k.logical_key == winit::keyboard::NamedKey::Process {
                    return true;
                }
                if !s.busy() && !k.repeat && self.options.bind(Act::Map) == Bind::Key(code) {
                    self.close_map();
                    return true;
                }
                In::Key { code, text: k.text.as_deref(), shift: self.shift, ctrl: self.ctrl, paste: &mut paste }
            }
            WindowEvent::Ime(winit::event::Ime::Commit(t)) => In::Commit(t),
            WindowEvent::Ime(winit::event::Ime::Preedit(t, _)) => In::Preedit(t),
            _ => return false,
        };
        for c in self.map.input(g, &mut self.options.map, e) {
            match c {
                Cmd::Close => {
                    self.close_map();
                    return true;
                }
                Cmd::Teleport(x, y, z) => {
                    self.camera.game.teleport(x, y, z);
                    self.close_map();
                    return true;
                }
                Cmd::Copy(t) => {
                    if let Some(s) = self.egui_state.as_mut() {
                        s.set_clipboard_text(t);
                    }
                }
                Cmd::Click => self.fx.sounds.click(),
                Cmd::SaveOptions => self.save_options(),
            }
        }
        self.update_cursor();
        true
    }

    /// 关掉界面后补上还按着的移动键。
    fn hold_pressed(&mut self) {
        for b in self.pressed.iter().filter(|b| matches!(b, Bind::Key(_))) {
            for a in self.options.acts(*b) {
                self.camera.hold(a);
            }
        }
    }

    /// 一项设置改了，马上生效。
    fn apply_option(&mut self, o: Opt) {
        match o {
            Opt::RenderDistance | Opt::FarView | Opt::LodLevels => {
                (self.view, self.lod_levels) = (self.options.render_distance, self.options.levels());
                self.streamer.set_view(self.view);
                self.lod.configure(((self.view - 1) * 16) as f32, self.far_levels());
                self.packs.set_distant(self.lod_levels > 0);
                if let Some(b) = &self.camera.local.beside {
                    b.set_view(self.view, self.lod_reach() as i32);
                }
                self.camera.apply_options(&self.options); // 连着的服务器照它给区块
            }
            Opt::Vsync => {
                if let Some(r) = self.renderer.as_mut() {
                    r.set_policy(if self.options.vsync { PresentPolicy::Vsync } else { PresentPolicy::LowLatency });
                }
            }
            Opt::GuiScale => {
                if let (Some(g), Some(w)) = (self.gui.as_mut(), self.window.as_ref()) {
                    let sz = w.inner_size();
                    g.max_scale = self.options.gui_scale;
                    let old = g.scale as f32;
                    g.resize(sz.width.max(1), sz.height.max(1));
                    let k = old / g.scale as f32;
                    g.mouse = (g.mouse.0 * k, g.mouse.1 * k);
                }
            }
            Opt::Fullscreen => {
                if let Some(w) = &self.window {
                    w.set_fullscreen(self.options.fullscreen.then_some(winit::window::Fullscreen::Borderless(None)));
                }
            }
            Opt::Volume(_) => self.fx.sounds.set_volumes(&self.options),
            Opt::SoundDevice => self.fx.sounds.open_device(&self.options),
            Opt::ShaderPack => self.packs.choose(self.options.shader_pack.clone()),
            Opt::ModelPart(_) => player_model::OUTER_LAYERS.store(self.options.model_mask(), std::sync::atomic::Ordering::Relaxed),
            _ => self.camera.apply_options(&self.options),
        }
    }

    fn save_options(&self) {
        if !self.automated {
            self.options.save();
        }
    }

    /// 菜单打开时截住输入。返回 true = 用掉了。
    fn menu_input(&mut self, el: &Quit, event: &WindowEvent) -> bool {
        // 服务端在自己的线程上时要等它答，只在按下的时候问，鼠标移动不问
        let ask = self.camera.local.beside.is_none() || matches!(event, WindowEvent::MouseInput { .. } | WindowEvent::KeyboardInput { .. });
        let world = (ask && self.menu.as_ref().is_some_and(|m| m.in_world)).then(|| self.world_options());
        let (Some(m), Some(g)) = (self.menu.as_mut(), self.gui.as_mut()) else { return false };
        if ask {
            m.world = world;
        }
        let o = &mut self.options;
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let s = g.scale as f32;
                let y = g.mouse.1;
                g.mouse = (position.x as f32 / s, position.y as f32 / s);
                let dy = g.mouse.1 - y;
                m.mouse_move(g, o, dy);
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => m.mouse_down(g, o, mouse_number(*button), self.shift),
            WindowEvent::MouseInput { button: MouseButton::Left, .. } => m.mouse_up(),
            WindowEvent::MouseWheel { delta, .. } => {
                g.wheel_used = m.scrolls();
                m.wheel(wheel(o, delta) as f32);
            }
            WindowEvent::KeyboardInput { event: k, .. } => {
                // 输入法正在处理的键不算（winit 在 Windows 上照样会发过来）
                if k.state == ElementState::Pressed
                    && k.logical_key != winit::keyboard::NamedKey::Process
                    && let PhysicalKey::Code(code) = k.physical_key
                {
                    let es = &mut self.egui_state;
                    m.key(g, o, code, k.text.as_deref(), self.shift, self.ctrl, k.repeat, &mut || es.as_mut().and_then(|s| s.clipboard_text()));
                } else if k.state == ElementState::Released
                    && let PhysicalKey::Code(code) = k.physical_key
                {
                    m.key_up(g, o, code);
                }
            }
            WindowEvent::Ime(winit::event::Ime::Commit(t)) => {
                if !m.ime_area(g, t) {
                    m.ime(t);
                }
            }
            WindowEvent::Ime(winit::event::Ime::Preedit(t, _)) => m.preedit(t),
            WindowEvent::Ime(_) => {}
            WindowEvent::DroppedFile(p) => m.drop_file(g, p.clone()),
            _ => return false,
        }
        // 办一件事可能又添上几件
        while let Some(m) = self.menu.as_mut().filter(|m| !m.cmds.is_empty()) {
            for c in std::mem::take(&mut m.cmds) {
                self.menu_cmd(el, c);
            }
        }
        self.update_cursor();
        true
    }

    fn menu_cmd(&mut self, el: &Quit, c: Cmd) {
        match c {
            Cmd::Click => self.fx.sounds.click(),
            Cmd::Resume => self.close_menu(),
            Cmd::Check { line, after } => {
                let why = self.camera.game.check_command(&line);
                if let Some(m) = self.menu.as_mut() {
                    m.command_checked(line, after, why);
                }
            }
            Cmd::Run(line) => self.say_line(&format!("/{line}")),
            Cmd::Suggest(text) => self.open_chat(&text),
            Cmd::OpenUrl(url) => gui::menu::open_url(&url),
            Cmd::QuitToTitle => self.close_world(),
            Cmd::Quit => el.exit(),
            Cmd::ShaderPanel => {
                self.menu = None;
                self.panel_open = true;
            }
            Cmd::Open { dir, new } => self.open_world(&dir, new),
            Cmd::Changed(o) => self.apply_option(o),
            Cmd::Save => self.save_options(),
            Cmd::Language => {
                if let Some(g) = self.gui.as_mut() {
                    g.load_lang(&self.options.language);
                }
            }
            Cmd::PackOptions { edits, reset } => self.packs.apply_options(&edits, reset),
            Cmd::World(edits) => self.on_world(move |g, w| edits.apply(g, w)),
            Cmd::GameRules(entries) => self.on_world(move |g, w| drop(g.act(::game::Action::SetGameRules { entries }, w))),
            Cmd::ResourcePacks(chosen) => self.choose_packs(&chosen),
            Cmd::Copy(t) => {
                if let Some(s) = self.egui_state.as_mut().filter(|_| !t.is_empty()) {
                    s.set_clipboard_text(t);
                }
            }
        }
    }

    /// 指针样子和输入法开关（打字时才开，不然中文输入法会吃掉 WASD）。
    fn update_cursor(&mut self) {
        let Some(w) = &self.window else { return };
        if self.panel_open {
            (self.ime_on, self.cursor) = (false, Default::default());
            return; // 面板自己管
        }
        let icon = match (&self.menu, &self.gui) {
            (Some(m), Some(g)) if self.options.cursor_changes => m.cursor(g),
            (None, Some(g)) if self.options.cursor_changes && self.map.screen.as_ref().is_some_and(|s| s.pointing(g)) => winit::window::CursorIcon::Pointer,
            _ => Default::default(),
        };
        if icon != self.cursor {
            self.cursor = icon;
            w.set_cursor(icon);
        }
        let field = self.gui.as_ref().and_then(|g| g.screen.as_ref().and_then(|s| g.jei.as_ref().and_then(|j| j.field()).or(s.typing())));
        let field = field.or(self.map.screen.as_ref().and_then(|s| s.typing()));
        let field = field.or(self.gui.as_ref().and_then(|g| g.page.as_ref()?.typing()));
        let field = field.or(self.gui.as_ref().filter(|g| g.chat.open.is_some()).map(|g| [2.0, g.size.1 - 14.0, g.size.0 - 4.0, 12.0]));
        let sign = self.gui.as_ref().is_some_and(|g| g.sign.is_some());
        let ime = field.is_some() || sign || self.menu.as_ref().is_some_and(|m| m.typing());
        if ime != self.ime_on {
            self.ime_on = ime;
            w.set_ime_allowed(ime);
        }
        if ime && let Some(g) = &self.gui {
            // 候选框放在输入框下面
            let s = g.scale as f32;
            let [x, y, fw, fh] = self.menu.as_ref().and_then(|m| m.field_rect()).or(field).unwrap_or([g.size.0 / 2.0, g.size.1 / 2.0, 1.0, 12.0]);
            w.set_ime_cursor_area(winit::dpi::PhysicalPosition::new((x * s) as i32, (y * s) as i32), PhysicalSize::new((fw * s) as u32, (fh * s) as u32));
        }
    }

    /// 世界里按下 / 松开一个绑定了的键。
    fn bind_event(&mut self, b: Bind, down: bool, repeat: bool) {
        let taken = modkeys::on_input_with(&self.options, modapi::client::ClientContent::of(&self.camera.game.lv.hooks), b, down, repeat, false, self.mods());
        if repeat || taken {
            return;
        }
        for a in self.options.acts(b) {
            if !self.camera.act(a, down) && down {
                self.do_act(a);
            }
            if self.ui.modal() || self.menu.is_some() || self.map.screen.is_some() || self.gui.as_ref().is_some_and(|g| g.screen.is_some() || g.sign.is_some() || g.page.is_some() || g.chat.open.is_some() || g.modes.is_some()) {
                break;
            }
        }
    }

    /// 按键发一个界面动作，把提示、挥手接回来。
    fn key_ui(&mut self, a: UiAct) {
        let mut w = WorldEdit(&mut self.streamer, &self.lod);
        let mut port = Port::new(&mut self.camera.game, &mut w);
        port.ui(a);
        for o in port.take_out() {
            self.key_out(o);
        }
    }

    fn key_out(&mut self, o: UiOut) {
        match o {
            UiOut::Swing => self.camera.hands.swing.start(),
            UiOut::Say(k) => (self.camera.say, self.camera.say_args) = (Some(k), Vec::new()),
            UiOut::Switched(key, s) => {
                if let Some(g) = self.gui.as_mut() {
                    let name = g.stack_name(&s);
                    g.message = (g.fill(key, &[&name]), 60);
                }
            }
            _ => {}
        }
    }

    /// 联机时服务端办完动作发回来的：开着容器界面的交给它，别的和单人时按键、整页界面的一样。
    fn remote_outs(&mut self) {
        for o in std::mem::take(&mut self.camera.replica.inventory.outs) {
            if matches!(o, UiOut::Sound { .. } | UiOut::Ghost(_) | UiOut::Mail(_))
                && let Some(mut sc) = self.gui.as_mut().and_then(|g| g.screen.take())
            {
                sc.out(&self.camera.game.inv, o);
                self.screen_actions(&mut sc);
                if let Some(g) = self.gui.as_mut() {
                    g.screen = Some(sc);
                }
            } else {
                self.key_out(o);
            }
        }
    }

    fn key_act(&mut self, action: PlayerAct) {
        let a = ::game::Action::PlayerAction { action, pos: glam::IVec3::ZERO, direction: glam::IVec3::ZERO };
        self.camera.game.act(a, &mut WorldEdit(&mut self.streamer, &self.lod));
    }

    /// 换到快捷栏第几格（拿着枪的先收枪，收好才换）。
    fn hotbar(&mut self, n: usize) {
        if let Some(n) = self.camera.guns.select(&self.camera.game.inv, n) {
            self.camera.game.act(::game::Action::SetCarriedItem { slot: n as i16 }, &mut WorldEdit(&mut self.streamer, &self.lod));
        }
    }

    /// 按一下就做的事。
    fn do_act(&mut self, a: Act) {
        if self.eff_act(a) {
            return;
        }
        let playing = self.camera.game.player.mode != GameMode::Spectator;
        match a {
            Act::Inventory => self.open_inventory(),
            Act::Chat | Act::Command => self.open_chat(if a == Act::Command { "/" } else { "" }),
            Act::QuickActions => {
                if let Some(d) = self.camera.game.cmd.engine.dialogs().quick_actions() {
                    self.show_dialog(d);
                }
            }
            Act::PackOpen => {
                if let Some(w) = backpack::first(&self.camera.game.inv) {
                    self.open_backpack(w);
                }
            }
            // C 键：身上每个背包都对着准星指的箱子存取（InventoryInteractionPayload）
            Act::PackInteract if playing => {
                let Some(h) = self.camera.interact.hit().copied() else { return };
                self.key_ui(UiAct::PackInteract { pos: h.pos, face: sim::place::dir_of(h.normal) });
            }
            // 换工具键（高级工具切换）
            Act::PackToolSwap if playing => {
                if let Some(h) = self.camera.interact.hit().copied() {
                    self.key_ui(UiAct::PackSwap(h.pos));
                }
            }
            Act::PackToggle1 | Act::PackToggle2 | Act::PackToggle3 | Act::PackToggle4 | Act::PackToggle5 if self.alt => {
                self.key_ui(UiAct::PackSwitch(a as usize - Act::PackToggle1 as usize));
            }
            Act::NvgToggle if playing => {
                let now = self.camera.game.ticks;
                self.camera.warborn.toggle_nvg(&mut Port::new(&mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod)), now);
            }
            Act::RebToggle if playing => crate::warborn::toggle_reb(&mut Port::new(&mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod))),
            // RackKeyHandler.beginHold → /kgrack：8 格内最近的高级厨具架，打开它的快捷界面
            Act::KgRack if playing && self.camera.game.player.mode != GameMode::Spectator => {
                let Bind::Key(key) = self.options.bind(Act::KgRack) else { return };
                let c = &mut self.camera;
                let at = c.game.player.pos;
                match Port::new(&mut c.game, &mut WorldEdit(&mut self.streamer, &self.lod)).look(|e, _| e.rack_nearest(at)) {
                    Some(p) => self.open_page(guns::ui::Page::Rack(Box::new(kgrack::Shortcut::new(p, key)))),
                    None => (c.say, c.say_args) = (Some("message.kaleidoscope_grilling.rack_not_found"), Vec::new()),
                }
            }
            Act::Curios => {
                self.open_inventory();
                if let Some(s) = self.gui.as_mut().and_then(|g| g.screen.as_mut()) {
                    s.wear(true);
                }
            }
            Act::DrawBack | Act::DrawBelt | Act::Drop | Act::SwapHands if playing && self.camera.game.inv.carry.is_some() => {}
            Act::DrawBack | Act::DrawBelt if playing => {
                let c = &mut self.camera;
                let k = if a == Act::DrawBack { curio::BACK } else { curio::BELT };
                if c.guns.holster(&c.game.inv, k) {
                    if c.game.inv.clone().draw(k) {
                        c.local.gun(::game::guns::GunAct::Holster { slot: k }, &mut c.game, &mut WorldEdit(&mut self.streamer, &self.lod));
                    } else if let Some(g) = &mut self.gui {
                        g.message = (g.tr("curios.full"), 60);
                    }
                }
            }
            Act::Attachments if playing => {
                if self.camera.game.inv.selected_stack().is_some_and(|s| guns::ui::stands(&s)) {
                    self.open_page(guns::ui::Page::Parts(guns::ui::Parts::new()));
                }
            }
            Act::Drop if playing => {
                // 丢出手上的：Ctrl 整组，否则 1 个；挥手。丢出事件（mod-interaction-events D7）在权威一侧
                if self.camera.game.inv.selected_stack().is_some() {
                    self.key_act(if self.ctrl { PlayerAct::DropAllItems } else { PlayerAct::DropItem });
                    self.camera.hands.swing.start();
                }
            }
            Act::SwapHands if playing => {
                // 主副手交换
                let c = &mut self.camera;
                if c.guns.operable().is_some() {
                    c.guns.press(guns::Press::Swap);
                } else if guns::off_ok(c.game.inv.selected_stack()) {
                    self.key_act(PlayerAct::SwapItemWithOffhand);
                }
            }
            Act::Occlusion => self.occlusion = !self.occlusion,
            Act::ShaderPanel => {
                self.panel_open = !self.panel_open;
                if self.panel_open {
                    self.set_grab(false);
                    self.camera.release_all();
                }
            }
            Act::Map => {
                // 沉浸原油的“镜像投影”默认也是 M：拿着选好多方块的投影仪时按 M 是镜像，不开地图
                if let Some(k) = projector::flip(&mut Port::new(&mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod))) {
                    (self.camera.say, self.camera.say_args) = (Some(k), Vec::new());
                } else {
                    self.open_map();
                }
            }
            // 拿着枪的时候 B 是切换射击模式
            Act::NewPoint if self.camera.guns.main.is_none() => {
                let pos = self.camera.game.player.pos.floor().as_ivec3().to_array();
                if self.open_map().is_some() {
                    self.map.new_point(pos);
                    self.update_cursor();
                }
            }
            Act::PointList => {
                if let Some(s) = self.open_map() {
                    s.show_points();
                }
            }
            Act::MinimapIn | Act::MinimapOut => {
                self.options.map.zoom_by(if a == Act::MinimapIn { 1 } else { -1 });
                self.save_options();
            }
            Act::ToggleGui => self.hide_gui = !self.hide_gui,
            Act::Perspective => self.camera.cycle_camera(),
            Act::GameMode => self.open_modes(),
            Act::FreezeCull => {
                self.frozen_cull = match self.frozen_cull {
                    Some(_) => None,
                    None => Some(self.camera.camera(&WorldView(&self.streamer)).1),
                }
            }
            Act::Stats => {} // 松开才切，见 `debug_key`
            _ => {
                if let Some(n) = a.hotbar() {
                    self.hotbar(n);
                }
            }
        }
    }

    /// 现在最多画多少帧（FramerateLimitTracker）：标题画面 60，最小化 10，1 分钟没操作 30、10 分钟 10。
    fn frame_limit(&self) -> Option<u32> {
        if self.automated {
            return None;
        }
        let o = &self.options;
        let mut n = o.framerate_limit;
        if !self.in_world {
            n = n.min(60);
        }
        if self.window.as_ref().is_some_and(|w| w.is_minimized() == Some(true)) {
            n = 10;
        } else if o.inactivity_afk {
            n = match self.last_input.elapsed().as_secs() {
                600.. => n.min(10),
                60.. => n.min(30),
                _ => n,
            };
        }
        (n < options::UNLIMITED).then_some(n)
    }

    /// 鼠标放到屏幕中间（原版打开界面时鼠标在正中）。
    fn center_mouse(&mut self) {
        let (Some(w), Some(g)) = (&self.window, self.gui.as_mut()) else { return };
        let sz = w.inner_size();
        let _ = w.set_cursor_position(winit::dpi::PhysicalPosition::new(sz.width as f64 / 2.0, sz.height as f64 / 2.0));
        g.mouse = (sz.width as f32 / 2.0 / g.scale as f32, sz.height as f32 / 2.0 / g.scale as f32);
    }

    /// 打开物品栏（生存 InventoryScreen / 创造 CreativeModeInventoryScreen），放开鼠标。
    fn open_inventory(&mut self) {
        if self.camera.game.inv.carry.is_some() {
            return; // 抱着东西开不了背包（Carry On 关掉容器界面）
        }
        let Some(g) = self.gui.as_mut() else { return };
        let mode = self.camera.game.player.mode;
        if mode == GameMode::Spectator {
            return;
        }
        self.camera.game.open_own();
        g.screen = Some(gui::screen::Screen::open(mode == GameMode::Creative, g.creative_tab, g.size, &self.options.recipe_book));
        self.camera.release_all();
        self.set_grab(false);
        self.center_mouse();
        self.update_cursor();
    }

    /// 打开方块的界面（箱子、工作台……）或告示牌。
    /// 联机时服务器让开、关容器的界面（`ClientPacketListener.handleOpenScreen`、`handleContainerClose`）。里面的东西已经在 `Game::menu` 里。
    fn remote_screen(&mut self, s: replica::inventory::Screen) {
        let Some(g) = self.gui.as_mut() else { return };
        match s {
            replica::inventory::Screen::Open => {
                let game = &self.camera.game;
                // 又被关掉了的，后面跟着一条关
                let Some(m) = game.menu.menu else { return };
                let Some(mut sc) = gui::screen::Screen::try_block(m, game.menu.state, &game.lv, g.size, &self.options.recipe_book) else { return };
                sc.c.clone_from(&game.menu);
                g.screen = Some(sc);
                self.camera.release_all();
                self.set_grab(false);
                self.center_mouse();
                self.update_cursor();
            }
            replica::inventory::Screen::Close => {
                if g.screen.as_ref().is_some_and(|s| s.menu.is_some()) {
                    self.close_screen();
                }
            }
        }
    }

    fn open_block(&mut self, m: sim::uses::Menu) {
        let Some(g) = self.gui.as_mut() else { return };
        let p = m.pos();
        if let sim::uses::Menu::Pack(p) = m {
            return self.open_backpack(backpack::Where::Block(p));
        }
        if let sim::uses::Menu::Print(p) = m {
            // 还没打开好：按了没反应（原版也是）
            if self.camera.guns.printers.at(p) == Some(guns::printer::At::Idle) {
                let page = guns::ui::Page::Print(Box::new(guns::ui::Print::new(p, g)));
                self.open_page(page);
            }
            return;
        }
        let id = sim::Blocks::block(&WorldView(&self.streamer), p.x, p.y, p.z);
        {
            use home::page::{HomePage, Name, Paint};
            let page = match m {
                sim::uses::Menu::Computer(p) => Some(HomePage::Computer(home::computer::Computer::new(p))),
                sim::uses::Menu::Cc(p, cid) => {
                    let game = &self.camera.game;
                    // 口袋电脑没有方块，界面跟着人
                    let pocket = p == ::game::menu::HERE;
                    let p = if pocket { game.player.pos.floor().as_ivec3() } else { p };
                    Some(HomePage::Cc(Box::new(home::cc::CcPage::new(p, cid, pocket, game.lv.cc_out(cid)))))
                }
                sim::uses::Menu::Paint(p) => Some(HomePage::Paint(Paint::new(p))),
                sim::uses::Menu::Name(p) => Some(HomePage::Name(Name::new(p, id))),
                sim::uses::Menu::Config(p) if home::mif::MifGui::fits(id) => Some(HomePage::IeMif(home::mif::MifGui::new(p, &self.camera.replica.block_entities))),
                sim::uses::Menu::Config(p) => Some(HomePage::IeRs(home::iecfg::RsConfig::new(p, id, &self.camera.replica.block_entities))),
                sim::uses::Menu::Text(p) => {
                    let w = WorldView(&self.streamer);
                    Some(HomePage::Text(home::text::TextPage::new(p, &self.camera.replica.block_entities, &|q| sim::Blocks::block(&w, q.x, q.y, q.z))))
                }
                _ => None,
            };
            if let Some(page) = page {
                return self.open_page(guns::ui::Page::Home(Box::new(page)));
            }
        }
        if let sim::uses::Menu::Sign(p, back) = m {
            let s = self.camera.replica.block_entities.get(p).and_then(|b| b.sign.as_deref());
            g.sign = Some(gui::sign::SignEdit::new(p, back, id, s));
        } else {
            let Some(sc) = gui::screen::Screen::try_block(m, id, &self.camera.game.lv, g.size, &self.options.recipe_book) else { return };
            g.screen = Some(sc);
            self.camera.game.open_menu(m, id, &mut WorldEdit(&mut self.streamer, &self.lod));
        }
        self.camera.release_all();
        self.set_grab(false);
        self.center_mouse();
        self.update_cursor();
    }

    /// 打开改枪、打印机的界面。
    fn open_page(&mut self, page: guns::ui::Page) {
        let Some(g) = self.gui.as_mut() else { return };
        g.page = Some(page);
        self.camera.release_all();
        self.set_grab(false);
        self.center_mouse();
        self.update_cursor();
    }

    /// 打开背包：第一次打开时给它一份自己的格子（编号写进物品 tag）。
    /// ToolboxItem.use → ToolboxMenu.makeFromItem：手上那件的东西搬进临时的方块实体，开界面；那一格锁住。
    fn open_toolbox(&mut self, slot: Option<usize>) {
        let Some(g) = self.gui.as_mut() else { return };
        let game = &mut self.camera.game;
        if !game.open_toolbox(slot, &mut WorldEdit(&mut self.streamer, &self.lod)) {
            return;
        }
        let Some(m) = game.menu.menu else { return };
        let sc = gui::screen::Screen::block(m, game.menu.state, &game.lv, g.size, &self.options.recipe_book);
        g.screen = Some(sc);
        self.camera.release_all();
        self.set_grab(false);
        self.center_mouse();
        self.update_cursor();
    }

    fn open_manual(&mut self) {
        let mut m = self.manual.take().unwrap_or_else(|| Box::new(manual::Manual::new()));
        m.reopen();
        self.open_page(guns::ui::Page::Manual(m));
    }

    fn open_backpack(&mut self, at: backpack::Where) {
        let game = &mut self.camera.game;
        let Some((pack, s)) = game.open_pack(at) else { return };
        let Some(g) = self.gui.as_ref() else { return };
        let title = g.stack_name(&s);
        let creative = game.player.mode == GameMode::Creative;
        let screen = backpack::screen::Screen::new(at, pack, title, creative, &game.lv);
        self.open_page(guns::ui::Page::Pack(Box::new(screen)));
    }

    fn close_page(&mut self) {
        let Some(mut p) = self.gui.as_mut().and_then(|g| g.page.take()) else { return };
        let mut out = Vec::new();
        if let guns::ui::Page::Pack(s) = &mut p {
            s.close(&mut Port::new(&mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod)), &mut out);
        }
        p.close(&mut Port::new(&mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod)), &mut out);
        if let guns::ui::Page::Home(h) = &mut p
            && let home::page::HomePage::Cc(c) = &mut **h
        {
            c.release();
            cc_send(c, &mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod));
        }
        if self.camera.remote() && matches!(p, guns::ui::Page::Home(_) | guns::ui::Page::Print(_)) {
            self.key_ui(UiAct::ClosePage);
        }
        if let guns::ui::Page::Manual(m) = p {
            self.manual = Some(m);
        }
        self.page_out(out);
        self.update_cursor();
        self.set_grab(true);
        self.hold_pressed();
    }

    fn page_frame(&mut self, dt: f64) {
        let Some(mut p) = self.gui.as_mut().and_then(|g| g.page.take()) else { return };
        if let guns::ui::Page::Wheel(w) = &mut p {
            w.view = self.eff_view();
        }
        let c = &mut self.camera;
        let at = match &p {
            guns::ui::Page::Print(p) => c.guns.printers.at(p.pos),
            _ => None,
        };
        let mut out = Vec::new();
        if let guns::ui::Page::Pack(s) = &mut p {
            s.frame(&mut Port::new(&mut c.game, &mut WorldEdit(&mut self.streamer, &self.lod)), &mut out);
        }
        if let guns::ui::Page::Rack(r) = &mut p {
            let q = r.pos;
            let here = sim::level::kind(sim::Blocks::block(&WorldView(&self.streamer), q.x, q.y, q.z)) == sim::level::Kind::KgRack;
            if !r.frame(&c.game.inv, &c.game.lv, here && (q.as_dvec3() + 0.5).distance_squared(c.game.player.pos) <= 64.0, dt) {
                out.push(guns::ui::Out::Close);
            }
        }
        p.frame(&mut Port::new(&mut c.game, &mut WorldEdit(&mut self.streamer, &self.lod)), c.guns.now, dt, at, &mut out);
        if let (guns::ui::Page::Build(b), Some(g)) = (&mut p, self.gui.as_ref())
            && b.frame(g, dt, &mut out)
        {
            out.push(guns::ui::Out::Close);
        }
        if let guns::ui::Page::Home(h) = &mut p {
            let w = WorldView(&self.streamer);
            h.frame(&c.replica.block_entities, &|p| sim::Blocks::block(&w, p.x, p.y, p.z), c.replica.level.clock.now(), dt, &mut out);
            if let home::page::HomePage::Cc(q) = &mut **h {
                q.frame(c.game.lv.cc_out(q.id), dt);
                cc_send(q, &mut c.game, &mut WorldEdit(&mut self.streamer, &self.lod));
            }
        }
        if let Some(g) = self.gui.as_mut() {
            g.page = Some(p);
        }
        self.page_out(out);
    }

    /// 界面要做的事。
    fn page_out(&mut self, out: Vec<guns::ui::Out>) {
        use guns::ui::Out;
        for o in out {
            match o {
                Out::Sound(n) => self.fx.sounds.play(options::SND_PLAYER, n, None, 1.0, 1.0),
                Out::Craft(p, on) => {
                    let now = self.camera.guns.now;
                    self.camera.guns.printers.craft(p, now, on);
                }
                Out::Copy(t) => {
                    if let Some(es) = self.egui_state.as_mut().filter(|_| !t.is_empty()) {
                        es.set_clipboard_text(t);
                    }
                }
                Out::Retro(n) => self.fx.sounds.play(options::SND_PLAYER, n, None, 1.0, 0.5),
                Out::Home(d) => {
                    self.home_do(d);
                }
                Out::Build(d) => self.eff_do(d),
                Out::Eff(a) => self.eff_apply(*a),
                Out::Close => self.close_page(),
                Out::Say(k) => (self.camera.say, self.camera.say_args) = (Some(k), Vec::new()),
            }
        }
    }

    /// 整页的家具界面上点了什么。
    fn home_do(&mut self, d: home::Do) {
        let Some(d) = self.home_local(d) else { return };
        let mut w = WorldEdit(&mut self.streamer, &self.lod);
        let mut port = Port::new(&mut self.camera.game, &mut w);
        port.ui(UiAct::Home(d));
        for o in port.take_out() {
            if let ::game::menu::UiOut::Say(k) = o {
                (self.camera.say, self.camera.say_args) = (Some(k), Vec::new());
            }
        }
    }

    /// 只在本地画的那种当场办掉（返回 None），别的原样交回去。
    fn home_local(&mut self, d: home::Do) -> Option<home::Do> {
        if let home::Do::IeVibrate(from, to) = &d {
            for q in to {
                self.fx.world.vibration(*from, q.as_dvec3() + 0.5, 60);
            }
            return None;
        }
        self.camera.game.who = self.gui.as_ref().map_or(String::new(), |g| g.tr("entity.minecraft.player"));
        Some(d)
    }

    /// 改枪、打印机界面的输入。返回 true = 用掉了。
    fn page_input(&mut self, event: &WindowEvent) -> bool {
        use guns::ui::{In, Page};
        let Some(g) = self.gui.as_mut() else { return false };
        let Some(mut page) = g.page.take() else { return false };
        let mut close = false;
        // 按着 Alt 时轻松建造的轮盘开着，Alt + Z / X 开关背包升级也要能用
        let mut pack_toggle = None;
        let e = match event {
            WindowEvent::CursorMoved { position, .. } => {
                g.mouse = (position.x as f32 / g.scale as f32, position.y as f32 / g.scale as f32);
                Some(In::Move)
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = mouse_number(*button);
                Some(if *state == ElementState::Pressed { In::Down(b, self.shift) } else { In::Up(b) })
            }
            WindowEvent::MouseWheel { delta, .. } => Some(In::Wheel(wheel(&self.options, delta) as f32)),
            WindowEvent::KeyboardInput { event: k, .. } => match k.physical_key {
                PhysicalKey::Code(code) if k.state == ElementState::Pressed && k.logical_key != winit::keyboard::NamedKey::Process => {
                    let acts = self.options.acts(Bind::Key(code));
                    // 厨具架快捷界面：快捷栏的数字键直接拿那格
                    if let Page::Rack(r) = &mut page
                        && let Some(i) = acts.iter().find_map(|a| a.hotbar())
                    {
                        let mut out = Vec::new();
                        r.hotbar(i, &mut out);
                        g.page = Some(page);
                        self.page_out(out);
                        return true;
                    }
                    if matches!(page, Page::Wheel(_)) && self.alt && !k.repeat {
                        pack_toggle = acts.iter().find(|a| (Act::PackToggle1..=Act::PackToggle5).contains(a)).map(|&a| a as usize - Act::PackToggle1 as usize);
                    }
                    let shut = matches!(page, Page::Parts(_)) && !k.repeat && (acts.contains(&Act::Inventory) || acts.contains(&Act::Attachments));
                    // 背包界面：没在打字时 E / K 关掉，数字键、丢、副手对着格子用
                    if let Page::Pack(s) = &mut page
                        && s.typing().is_none()
                        && code != KeyCode::Escape
                    {
                        let mut out = Vec::new();
                        let slot_key = if acts.contains(&Act::Drop) {
                            Some(gui::screen::SlotKey::Drop)
                        } else if acts.contains(&Act::SwapHands) {
                            Some(gui::screen::SlotKey::Offhand)
                        } else {
                            acts.iter().find_map(|a| a.hotbar()).map(gui::screen::SlotKey::Hotbar)
                        };
                        let shut = !k.repeat && (acts.contains(&Act::Inventory) || acts.contains(&Act::PackOpen));
                        if let Some(key) = slot_key.filter(|_| !shut) {
                            s.key_slot(g, &mut Port::new(&mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod)), key, self.ctrl, &mut out);
                        }
                        g.page = Some(page);
                        self.page_out(out);
                        if shut {
                            self.close_page();
                        }
                        return true;
                    }
                    let back = code == KeyCode::Escape
                        && match &mut page {
                            Page::Build(b) => b.back(),
                            Page::Pack(s) => s.back(),
                            _ => false,
                        };
                    close = (code == KeyCode::Escape && !back) || shut;
                    Some(if close || back { In::Move } else { In::Key(code, k.text.as_deref(), self.shift, self.ctrl) })
                }
                PhysicalKey::Code(code) if k.state == ElementState::Released => Some(In::Release(code)),
                _ => Some(In::Move),
            },
            WindowEvent::Ime(winit::event::Ime::Commit(t)) => Some(In::Commit(t)),
            WindowEvent::Ime(winit::event::Ime::Preedit(t, _)) => Some(In::Preedit(t)),
            _ => None,
        };
        let mut out = Vec::new();
        if let Some(e) = e {
            let es = &mut self.egui_state;
            let paste = &mut || es.as_mut().and_then(|s| s.clipboard_text());
            if let Page::Pack(s) = &mut page {
                s.input(g, &mut Port::new(&mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod)), e, paste, &mut out);
            }
            page.input(g, &mut Port::new(&mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod)), e, self.camera.guns.now, paste, &mut out);
        }
        g.page = Some(page);
        self.page_out(out);
        if close {
            self.close_page();
        }
        if let Some(k) = pack_toggle {
            self.key_ui(UiAct::PackSwitch(k));
        }
        e.is_some()
    }

    /// 不走容器的界面（打印机、口袋电脑、工作站页、告示牌）：方块拆了、走远了就关掉。
    fn check_screen(&mut self) {
        let Some(g) = self.gui.as_ref() else { return };
        if let Some(guns::ui::Page::Print(q)) = &g.page {
            if (q.pos.as_dvec3() + 0.5).distance(self.camera.game.player.pos) > 8.0 {
                self.close_page();
            }
            return;
        }
        // 口袋电脑：拿着的那台换了就关（PocketHolder.isValid）
        if let Some(guns::ui::Page::Home(h)) = &g.page
            && let home::page::HomePage::Cc(c) = &**h
            && c.pocket
        {
            let held = [self.camera.game.inv.items[self.camera.game.inv.selected], self.camera.game.inv.offhand];
            if !held.iter().flatten().any(|s| s.name() == "system_pocket_computer" && sim::tech::cc::item_state(s).0 == Some(c.id)) {
                self.close_page();
            }
            return;
        }
        if let Some(guns::ui::Page::Home(h)) = &g.page {
            let p = h.pos();
            let fits = h.fits(sim::Blocks::block(&WorldView(&self.streamer), p.x, p.y, p.z));
            if !fits || (p.as_dvec3() + 0.5).distance(self.camera.game.player.pos) > 8.0 {
                self.close_page();
            }
            return;
        }
        // 方块的容器由权威一侧每刻判断（`Game::check_menu`），关了会通知过来；这里只剩告示牌
        let Some(p) = g.sign.as_ref().map(|s| s.pos) else { return };
        let id = sim::Blocks::block(&WorldView(&self.streamer), p.x, p.y, p.z);
        if sim::level::kind(id) != sim::level::Kind::Sign || (p.as_dvec3() + 0.5).distance(self.camera.game.player.pos) > 8.0 {
            self.close_sign();
        }
    }

    /// 死了：关掉开着的界面，打开死亡界面。物品栏在死的那一刻就掉出去了（`hooks::settle_death`，vanilla-parity design.md D3）。
    fn check_death(&mut self) {
        if std::mem::take(&mut self.camera.replica.own.respawned) {
            self.camera.reborn();
            self.hold_pressed();
        }
        if self.gui.is_none() {
            return;
        }
        let Some(message) = self.camera.replica.own.died.take() else { return };
        if self.map.screen.is_some() {
            self.close_map();
        }
        if self.options.map.deaths {
            self.map.points.died(self.camera.game.player.pos, self.streamer.height().min_y());
        }
        if self.gui.as_ref().is_some_and(|g| g.sign.is_some()) {
            self.close_sign();
        }
        self.close_page();
        if self.gui.as_ref().is_some_and(|g| g.screen.is_some()) {
            self.close_screen();
        }
        self.camera.release_all();
        // 规则 `immediate_respawn`：不出死亡界面，马上重生（`ClientPacketListener.handlePlayerCombatKill`）
        if self.camera.replica.own.immediate_respawn {
            self.camera.local.ask_respawn();
            return;
        }
        // 规则 `show_death_messages` 关着时是空的；聊天栏里那一句由服务端说给所有人（`ServerPlayer.die`）
        let text = self.gui.as_ref().map_or(String::new(), |g| component::text(&message, &|key, args| commands::fill(g.tr(key), args)));
        self.set_grab(false);
        self.center_mouse();
        let score = self.camera.game.player.xp.score;
        if let Some(g) = self.gui.as_mut() {
            g.death = Some(gui::death::Death::new(text, score));
        }
    }

    /// 死亡界面的输入。返回 true = 用掉了。
    fn death_input(&mut self, event: &WindowEvent) -> bool {
        use gui::death::Choice;
        let Some(g) = self.gui.as_mut() else { return false };
        let Some(mut d) = g.death.take() else { return false };
        let mut choice = None;
        match event {
            WindowEvent::CursorMoved { position, .. } => g.mouse = (position.x as f32 / g.scale as f32, position.y as f32 / g.scale as f32),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if d.click(g, &mut choice) {
                    self.fx.sounds.click();
                }
            }
            _ => {}
        }
        match choice {
            None => g.death = Some(d),
            Some(Choice::Respawn) => {
                self.camera.local.ask_respawn();
                self.set_grab(true);
            }
            Some(Choice::Title) => self.close_world(),
        }
        matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. } | WindowEvent::CursorMoved { .. } | WindowEvent::MouseWheel { .. })
    }

    /// 写完告示牌。
    fn close_sign(&mut self) {
        if let Some(s) = self.gui.as_mut().and_then(|g| g.sign.take()) {
            self.key_ui(UiAct::Sign { pos: s.pos, back: s.back, lines: s.text() });
        }
        self.update_cursor();
        self.set_grab(true);
        self.hold_pressed();
    }

    /// 告示牌界面、躺在床上时的输入。返回 true = 用掉了。
    /// 聊天框开着时截住输入（原版 ChatScreen）。
    fn chat_input(&mut self, event: &WindowEvent) -> bool {
        let Some(g) = self.gui.as_mut() else { return false };
        if g.chat.open.is_none() {
            return false;
        }
        let c = &self.camera;
        let names = |b: &str| commands::hints(b, c);
        let said = match event {
            WindowEvent::KeyboardInput { event: k, .. } if k.state == ElementState::Pressed && k.logical_key != winit::keyboard::NamedKey::Process => {
                let PhysicalKey::Code(code) = k.physical_key else { return true };
                let es = &mut self.egui_state;
                g.chat.key(code, k.text.as_deref(), self.shift, self.ctrl, &mut || es.as_mut().and_then(|s| s.clipboard_text()), &names)
            }
            WindowEvent::Ime(winit::event::Ime::Commit(t)) => {
                g.chat.ime(t, &names);
                gui::chat::Said::Nothing
            }
            WindowEvent::Ime(winit::event::Ime::Preedit(t, _)) => {
                g.chat.preedit(t);
                gui::chat::Said::Nothing
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dy = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => *y,
                    winit::event::MouseScrollDelta::PixelDelta(p) => (p.y / 20.0) as f32,
                };
                g.chat.wheel(dy);
                gui::chat::Said::Nothing
            }
            WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. } | WindowEvent::CursorMoved { .. } => gui::chat::Said::Nothing,
            _ => return false,
        };
        match said {
            gui::chat::Said::Nothing => {}
            gui::chat::Said::Copy(t) => {
                if let Some(es) = self.egui_state.as_mut() {
                    es.set_clipboard_text(t);
                }
            }
            gui::chat::Said::Close | gui::chat::Said::Send(_) => {
                if let gui::chat::Said::Send(line) = said {
                    self.say_line(&line);
                }
                if self.gui.as_ref().is_some_and(|g| g.screen.is_none() && g.page.is_none()) && self.menu.is_none() {
                    self.set_grab(true);
                    self.hold_pressed();
                }
                self.update_cursor();
            }
        }
        true
    }

    fn sign_input(&mut self, event: &WindowEvent) -> bool {
        let Some(g) = self.gui.as_mut() else { return false };
        let sleeping = self.camera.game.sleep.is_some();
        if g.sign.is_none() && !sleeping {
            return false;
        }
        if let WindowEvent::CursorMoved { position, .. } = event {
            g.mouse = (position.x as f32 / g.scale as f32, position.y as f32 / g.scale as f32);
        }
        let Some(mut s) = g.sign.take() else {
            // 床上：Esc 或点“起床”
            let esc = matches!(event, WindowEvent::KeyboardInput { event: k, .. } if k.state == ElementState::Pressed && k.physical_key == PhysicalKey::Code(KeyCode::Escape));
            let (w, h) = g.size;
            let (x, y) = (g.mouse.0 - (w / 2.0).floor() + 100.0, g.mouse.1 - h + 40.0);
            let over = (0.0..200.0).contains(&x) && (0.0..20.0).contains(&y);
            let click = over && matches!(event, WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. });
            if esc || click {
                self.camera.game.wake(&mut WorldEdit(&mut self.streamer, &self.lod));
                self.set_grab(true);
            }
            return matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. } | WindowEvent::CursorMoved { .. } | WindowEvent::MouseWheel { .. });
        };
        let mut close = false;
        let used = match event {
            WindowEvent::CursorMoved { .. } => true,
            WindowEvent::MouseInput { state, .. } => {
                if *state == ElementState::Pressed && s.click(g) {
                    self.fx.sounds.click();
                    close = true;
                }
                true
            }
            WindowEvent::KeyboardInput { event: k, .. } => {
                if k.state == ElementState::Pressed
                    && k.logical_key != winit::keyboard::NamedKey::Process
                    && let PhysicalKey::Code(code) = k.physical_key
                {
                    if code == KeyCode::Escape {
                        close = true;
                    } else {
                        let es = &mut self.egui_state;
                        let copy = s.key(g, code, k.text.as_deref(), self.shift, self.ctrl, &mut || es.as_mut().and_then(|s| s.clipboard_text()));
                        if let (Some(t), Some(es)) = (copy.filter(|t| !t.is_empty()), es.as_mut()) {
                            es.set_clipboard_text(t);
                        }
                    }
                }
                true
            }
            WindowEvent::Ime(winit::event::Ime::Commit(t)) => {
                s.ime(g, t);
                true
            }
            WindowEvent::Ime(winit::event::Ime::Preedit(t, _)) => {
                s.preedit(t);
                true
            }
            _ => false,
        };
        g.sign = Some(s);
        if close {
            self.close_sign();
        }
        used
    }

    fn close_screen(&mut self) {
        let Some(g) = self.gui.as_mut() else { return };
        if let Some(mut sc) = g.screen.take() {
            let mut w = WorldEdit(&mut self.streamer, &self.lod);
            let mut port = Port::new(&mut self.camera.game, &mut w);
            sc.close(&mut port);
            if sc.creative {
                g.creative_tab = sc.tab;
            }
            let books = sc.book.is_some();
            let mut dirty = false;
            if let Some(j) = &mut g.jei {
                j.close();
                dirty = std::mem::take(&mut j.dirty);
                if dirty {
                    self.options.jei = j.cfg.clone();
                }
            }
            self.screen_actions(&mut sc);
            if books || dirty {
                self.save_options();
            }
        }
        self.update_cursor();
        self.set_grab(true);
        self.hold_pressed();
    }

    /// 界面这一下以后要做的：放声音，把面板上点的交给权威一侧。
    fn screen_actions(&mut self, sc: &mut gui::screen::Screen) {
        use gui::screen::Action;
        // 交出去的动作办完可能又有声音、提示要放
        while !sc.actions.is_empty() {
            for a in std::mem::take(&mut sc.actions) {
                match a {
                    Action::Home(d) => {
                        let Some(d) = self.home_local(d) else { continue };
                        let mut w = WorldEdit(&mut self.streamer, &self.lod);
                        let mut port = Port::new(&mut self.camera.game, &mut w);
                        sc.ui(&mut port, UiAct::Home(d));
                    }
                    Action::Click => self.fx.sounds.click(),
                    Action::Sound { name, volume, vary } => {
                        let pitch = if vary { 0.8 + self.fx.world.rng.d() as f32 * 0.4 } else { 1.0 };
                        self.fx.sounds.play(options::SND_PLAYER, name, None, volume, pitch);
                    }
                    Action::Say(k) => (self.camera.say, self.camera.say_args) = (Some(k), Vec::new()),
                }
            }
        }
    }

    /// 物品栏打开时截住输入。返回 true = 用掉了这个事件。
    fn screen_input(&mut self, event: &WindowEvent) -> bool {
        let Some(g) = self.gui.as_mut() else { return false };
        if let WindowEvent::CursorMoved { position, .. } = event {
            g.mouse = (position.x as f32 / g.scale as f32, position.y as f32 / g.scale as f32);
        }
        let Some(mut sc) = g.screen.take() else { return false };
        let (mx, my) = g.mouse;
        let mut w = WorldEdit(&mut self.streamer, &self.lod);
        let mut port = Port::new(&mut self.camera.game, &mut w);
        sc.update(g, &mut port);
        if let Some(b) = &mut sc.book {
            b.hold = self.ctrl;
        }
        let mut close = false;
        // JEI 先看：在它的地方、或者配方窗口开着，就归它
        let mut jei = g.jei.take();
        let ctx = gui::jei::Ctx { mouse: (mx, my), shift: self.shift, ctrl: self.ctrl, under: sc.under(port.inv(), mx, my), typing: sc.typing().is_some() };
        let mine = jei.as_mut().is_some_and(|j| match event {
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    MouseButton::Middle => 2,
                    _ => return j.open(),
                };
                if *state == ElementState::Pressed { j.mouse_down(g, &ctx, b) } else { j.mouse_up(&mut port, &ctx, b) }
            }
            WindowEvent::MouseWheel { delta, .. } => j.wheel(ctx.mouse, wheel(&self.options, delta) as f32),
            WindowEvent::KeyboardInput { event: k, .. } => {
                if let (PhysicalKey::Code(code), ElementState::Pressed) = (k.physical_key, k.state)
                    && k.logical_key != winit::keyboard::NamedKey::Process
                {
                    let shut = self.options.acts(Bind::Key(code)).contains(&Act::Inventory);
                    let es = &mut self.egui_state;
                    j.key(code, k.text.as_deref(), &ctx, shut, &mut || es.as_mut().and_then(|s| s.clipboard_text()))
                } else {
                    j.open()
                }
            }
            WindowEvent::Ime(winit::event::Ime::Commit(t)) => j.ime(t, true),
            WindowEvent::Ime(winit::event::Ime::Preedit(t, _)) => j.ime(t, false),
            _ => false,
        });
        for d in jei.iter_mut().flat_map(|j| j.out.drain(..)) {
            match d {
                gui::jei::Do::Click => sc.actions.push(gui::screen::Action::Click),
                gui::jei::Do::Place(p, max) => {
                    sc.jei_place(&mut port, p, max);
                    sc.actions.push(gui::screen::Action::Click);
                }
                gui::jei::Do::Copy(t) => {
                    if let Some(es) = self.egui_state.as_mut() {
                        es.set_clipboard_text(t);
                    }
                }
            }
        }
        g.jei = jei;
        // 鼠标先给模组（容器界面的鼠标事件，mod-client-ui D5），见 gui/modscreen.rs
        use gui::modscreen::{MouseIn, dispatch};
        let hooks = port.game().lv.hooks.clone();
        let content = modapi::client::ClientContent::of(&hooks);
        let used = match event {
            _ if mine => {
                // 松开被 JEI 拿走时也要清掉模组的拖动键，不然之后每次移动都当成拖动
                if let WindowEvent::MouseInput { state: ElementState::Released, .. } = event {
                    g.mod_mouse_held = None;
                }
                g.wheel_used = true;
                true
            }
            WindowEvent::CursorMoved { .. } => {
                dispatch(content, &mut sc, g, &mut port, mx, my, self.shift, MouseIn::Move);
                true
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    MouseButton::Left => Some(0),
                    MouseButton::Right => Some(1),
                    MouseButton::Middle => Some(2),
                    _ => None,
                };
                if let Some(b) = b {
                    let m = if *state == ElementState::Pressed { MouseIn::Down(b) } else { MouseIn::Up(b) };
                    dispatch(content, &mut sc, g, &mut port, mx, my, self.shift, m);
                }
                true
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let y = wheel(&self.options, delta) as f32;
                dispatch(content, &mut sc, g, &mut port, mx, my, self.shift, MouseIn::Wheel(y));
                true
            }
            WindowEvent::KeyboardInput { event: k, .. } => {
                if k.state == ElementState::Pressed
                    && k.logical_key != winit::keyboard::NamedKey::Process
                    && let PhysicalKey::Code(code) = k.physical_key
                {
                    let searching = sc.creative && sc.tab == gui::screen::Tab::Search;
                    let acts = self.options.acts(Bind::Key(code));
                    let has = |a: Act| !searching && acts.contains(&a);
                    let digit = acts.iter().find_map(|a| a.hotbar());
                    match code {
                        KeyCode::Escape => close = !sc.escape(),
                        _ if sc.circuit_char(g, k.text.as_deref()) => {}
                        _ if sc.panel.as_mut().is_some_and(|p| {
                            let es = &mut self.egui_state;
                            p.key(g, code, k.text.as_deref(), self.ctrl, &mut || es.as_mut().and_then(|s| s.clipboard_text()))
                        }) => sc.circuit_flush(),
                        _ if sc.field().is_some() => {
                            let es = &mut self.egui_state;
                            let f = sc.field().unwrap();
                            let r = f.key(code, k.text.as_deref(), self.shift, self.ctrl, &mut || es.as_mut().and_then(|s| s.clipboard_text()));
                            if let (gui::menu::edit::Reply::Copy(t) | gui::menu::edit::Reply::Cut(t), Some(es)) = (r, es.as_mut())
                                && !t.is_empty()
                            {
                                es.set_clipboard_text(t);
                            }
                            sc.circuit_flush();
                        }
                        KeyCode::Enter | KeyCode::NumpadEnter if sc.again(&mut port, self.shift) => {}
                        _ if has(Act::Inventory) || has(Act::Curios) && sc.worn => close = true,
                        KeyCode::Backspace if searching => {
                            sc.search.pop();
                        }
                        _ if has(Act::Drop) => {
                            sc.key_slot(&mut port, mx, my, gui::screen::SlotKey::Drop, self.ctrl);
                        }
                        _ if has(Act::SwapHands) => {
                            sc.key_slot(&mut port, mx, my, gui::screen::SlotKey::Offhand, false);
                        }
                        _ if digit.is_some() && !(searching && k.text.is_some() && !sc_hover_grid(&sc)) => {
                            sc.key_slot(&mut port, mx, my, gui::screen::SlotKey::Hotbar(digit.unwrap()), false);
                        }
                        _ => {
                            if searching && let Some(t) = &k.text {
                                for c in t.chars().filter(|c| !c.is_control()) {
                                    if sc.search.chars().count() < 50 {
                                        sc.search.push(c);
                                    }
                                }
                            }
                        }
                    }
                }
                true
            }
            WindowEvent::Ime(winit::event::Ime::Commit(t)) => {
                if sc.panel.as_mut().is_some_and(|p| p.ime(g, t, true)) {
                } else if sc.creative && sc.tab == gui::screen::Tab::Search {
                    sc.search.push_str(t);
                } else if let Some(f) = sc.field() {
                    f.insert(t);
                }
                true
            }
            WindowEvent::Ime(winit::event::Ime::Preedit(t, _)) => {
                if sc.panel.as_mut().is_some_and(|p| p.ime(g, t, false)) {
                } else if let Some(f) = sc.field() {
                    f.preedit.clone_from(t);
                }
                true
            }
            _ => false,
        };
        sc.update(g, &mut port);
        if let Some(b) = &sc.book {
            self.options.recipe_book[b.kind] = [b.open, b.filter];
        }
        self.screen_actions(&mut sc);
        if let Some(g) = self.gui.as_mut() {
            g.screen = Some(sc);
        }
        if close {
            self.close_screen();
        } else if used {
            self.update_cursor(); // 切到搜索页要开输入法
        }
        used
    }

    fn set_grab(&mut self, on: bool) {
        let Some(w) = &self.window else { return };
        if on {
            let ok = w.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| w.set_cursor_grab(CursorGrabMode::Confined)).is_ok();
            w.set_cursor_visible(!ok);
            self.grabbed = ok;
        } else {
            let _ = w.set_cursor_grab(CursorGrabMode::None);
            w.set_cursor_visible(true);
            self.grabbed = false;
        }
    }
}

/// 逻辑线程接下来做什么。
enum Due {
    /// 渲染线程还没取走上一包：等事件。
    Event,
    /// 限帧，还没到时候。
    At(Instant),
    Frame,
}

impl App {
    /// 逻辑线程的循环：开窗口、收事件、做帧，直到该退出（openspec 变更 render-thread，design.md D8）。
    fn run(&mut self) {
        let quit = Quit::default();
        self.open(&quit);
        while !quit.asked() {
            match self.due() {
                Due::Event => {
                    let Ok(e) = self.line.from.recv() else { break };
                    self.take(&quit, e);
                }
                // 一小段一小段地睡：标准库的 sleep 用高精度定时器，通道带超时的等待差得多，跟不上限帧
                Due::At(t) => std::thread::sleep(t.saturating_duration_since(Instant::now()).min(std::time::Duration::from_millis(4))),
                Due::Frame => {
                    self.frame(&quit);
                    let record = matches!(self.bench, BenchPhase::Measuring(_));
                    self.latency.busy(self.line.take_busy(), record);
                }
            }
            // 已经到了的都算进下一帧
            while !quit.asked()
                && let Ok(e) = self.line.from.try_recv()
            {
                self.take(&quit, e);
            }
        }
        self.leave();
    }

    fn take(&mut self, quit: &Quit, e: front::Event) {
        match e {
            front::Event::Window(e) => self.window_event(quit, e),
            front::Event::Moved([dx, dy], at) => {
                self.moved = [self.moved[0] + dx, self.moved[1] + dy];
                if self.grabbed || self.args.test_mouse {
                    self.last_input = at;
                    self.latency.input(at);
                    self.camera.mouse(dx, dy);
                }
            }
            // 只为了叫醒：接着会走到 `due`
            front::Event::Drawn => {}
        }
    }

    fn due(&mut self) -> Due {
        if !self.can_draw() {
            return Due::Event;
        }
        if let Some(n) = self.frame_limit() {
            let now = Instant::now();
            // 最后一小段自己等：系统的定时唤醒会晚一点
            let spin = std::time::Duration::from_micros(1500);
            if self.next_frame > now + spin {
                return Due::At(self.next_frame - spin);
            }
            while Instant::now() < self.next_frame {
                std::hint::spin_loop();
            }
            self.next_frame = (self.next_frame + std::time::Duration::from_secs_f64(1.0 / n as f64)).max(now);
        }
        Due::Frame
    }

    /// 开窗口、建渲染器和界面。
    fn open(&mut self, quit: &Quit) {
        let attrs = Window::default_attributes().with_title(&self.options.game_title).with_inner_size(PhysicalSize::new(self.args.size.0, self.args.size.1));
        let attrs = if self.args.offscreen {
            attrs.with_active(false).with_decorations(false).with_position(winit::dpi::PhysicalPosition::new(-5000, 100))
        } else {
            attrs.with_fullscreen((self.options.fullscreen && !self.automated).then_some(winit::window::Fullscreen::Borderless(None)))
        };
        let window = match self.line.open_window(attrs) {
            Ok(w) => w,
            Err(e) => {
                self.error = Some(format!("创建窗口失败：{e}"));
                quit.exit();
                return;
            }
        };
        let policy = if self.args.vsync || self.options.vsync {
            PresentPolicy::Vsync
        } else if self.args.bench.is_some() {
            PresentPolicy::Uncapped
        } else {
            PresentPolicy::LowLatency
        };
        let size = window.inner_size();
        let Loaded { herd, terrain: assets, skins, animations } = self.assets.take().and_then(|h| h.join().ok()).unwrap_or_default();
        self.animations = animations;
        if assets::packs::active().is_empty() && self.options.resource_packs.iter().any(|i| i != assets::packs::VANILLA) {
            // 启动时没装上，退回去了（`packswap::first_bake`）
            self.options.resource_packs.clear();
            self.options.incompatible_resource_packs.clear();
            self.save_options();
        }
        let (herd, models) = herd.unwrap_or_else(mobs::Herd::load_shared);
        self.herd = Some(herd);
        self.wardrobe = skins::Wardrobe::new(skins, if self.automated { test_file("skins") } else { paths::skins() });
        // 游戏界面：自己开一个 jar 句柄（界面贴图第一次用时才读）。
        {
            let jar_path = assets::find_jar(self.args.jar.as_deref());
            let index = jar_path.as_deref().and_then(assets::AssetIndex::find);
            let jar = jar_path.as_deref().and_then(|p| assets::Jar::open(p).ok());
            let mut g = gui::Gui::new(jar, index.as_ref(), &self.options.language);
            g.max_scale = self.options.gui_scale;
            g.login = Some(account::Login::load(if self.automated { test_file("account.json") } else { paths::account() }));
            let mut mp = multiplayer::Multiplayer::new(if self.automated { test_file("multiplayer") } else { paths::multiplayer() });
            if !self.automated {
                mp.listen_lan = Some(Box::new(server::lan_ping::Detector::multicast));
            }
            g.multiplayer = Some(mp);
            let sz = window.inner_size();
            g.resize(sz.width.max(1), sz.height.max(1));
            if !self.in_world {
                let mut m = Menu::title(&mut g, &self.options, true);
                // 截图检查用：直接停在某一页
                if let Some(p) = self.args.ui_test.as_deref().and_then(Page::parse).filter(|&p| p != Page::Title) {
                    m.open(p, &g, &self.options);
                }
                self.menu = Some(m);
            }
            self.gui = Some(g);
        }
        let setup = painter::Setup {
            size: (size.width, size.height),
            policy,
            assets,
            skins: self.wardrobe.as_mut().map(|w| w.take_uploads()).unwrap_or_default(),
            mobs: models,
            shaders: paths::shaders(),
        };
        match painter::Painter::new(&window, setup, self.line.mouse.clone(), self.line.waker()) {
            Ok((mut r, assets)) => {
                if let Some(g) = self.gui.as_mut() {
                    g.icons.set_textures(assets.layers, assets.big);
                }
                println!("显卡：{}（驱动 {}），呈现模式 {}", r.info.gpu, r.info.driver, r.info.present_mode);
                // 系统叠加层（选中框、准星）。
                let (cw, ch, cpx) = CROSSHAIR.get().map(|c| (c.width, c.height, c.pixels.clone())).unwrap_or((0, 0, Vec::new()));
                // 读回上次退出时的光影设置。
                let last = paths::presets().join(format!("{}.json", self.args.preset.as_deref().unwrap_or(LAST_PRESET)));
                let last = std::fs::read_to_string(&last).ok().and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
                // 渲染线程停了的话，第一帧开头会报
                let _ = r.post(move |post| {
                    if let Err(e) = post.set_overlay(cw, ch, &cpx) {
                        eprintln!("界面叠加层编译失败：{e}");
                    }
                    if let Some(v) = last {
                        post.load_json(&v);
                    }
                    for m in &post.modules {
                        if let Some(e) = &m.error {
                            eprintln!("光影模块 {} 编译出错：\n{e}", m.file);
                        }
                    }
                });
                if let Some(name) = self.args.shaderpack.clone().or_else(|| self.options.shader_pack.clone()) {
                    self.packs.set_distant(self.lod_levels > 0);
                    self.packs.choose(Some(name));
                    // 自动测试等它编好再开始；世界还没加载，网格从头就照光影包要的做
                    if self.automated {
                        self.packs.poll(&mut r, true);
                    }
                }
                panel::install_cjk_font(&self.egui_ctx);
                self.egui_state = Some(egui_winit::State::new(
                    self.egui_ctx.clone(),
                    egui::ViewportId::ROOT,
                    &window,
                    Some(window.scale_factor() as f32),
                    None,
                    None,
                ));
                self.renderer = Some(r);
                self.ready_at = Some(Instant::now());
                self.window = Some(window);
                self.update_cursor();
            }
            Err(e) => {
                self.error = Some(e);
                quit.exit();
            }
        }
    }

    fn window_event(&mut self, el: &Quit, event: WindowEvent) {
        // 记下按着哪些键（不管现在谁在用输入）。
        match &event {
            WindowEvent::KeyboardInput { event: k, is_synthetic, .. } => {
                let PhysicalKey::Code(code) = k.physical_key else { return };
                let down = k.state == ElementState::Pressed;
                // 切回窗口时系统补发的按下不是真的按键（不然 Alt+Tab 回来会触发 Tab、Esc 之类）
                if *is_synthetic && down {
                    return;
                }
                self.last_input = Instant::now();
                match code {
                    KeyCode::ShiftLeft | KeyCode::ShiftRight => self.shift = down,
                    KeyCode::ControlLeft | KeyCode::ControlRight => self.ctrl = down,
                    KeyCode::AltLeft | KeyCode::AltRight => self.alt = down,
                    _ => {}
                }
                let b = Bind::Key(code);
                // 森罗烧烤：按着厨具架的键（Caps Lock）时，物品栏里点着合并热食（RackKeyHandler.capsHeld）
                if self.options.bind(Act::KgRack) == b {
                    kgrack::CAPS.store(down, std::sync::atomic::Ordering::Relaxed);
                }
                if down {
                    self.pressed.insert(b);
                } else {
                    self.pressed.remove(&b);
                }
                if b == self.options.bind(Act::Stats) {
                    self.debug_key(down);
                }
                // 全屏在哪都能按；正在打字、正在等绑定的键时不抢
                let busy = self.menu.as_ref().is_some_and(|m| m.capturing() || m.typing()) && !matches!(code, KeyCode::F1 | KeyCode::F11);
                let capturing = self.menu.as_ref().is_some_and(|m| m.capturing());
                // 截图也是
                if down && !k.repeat && !busy && !capturing && self.options.acts(b).contains(&Act::Screenshot) {
                    if let Some(r) = &mut self.renderer {
                        r.want_shot();
                    }
                    return;
                }
                if down && !k.repeat && !busy && !capturing && self.options.acts(b).contains(&Act::Fullscreen) {
                    self.options.fullscreen = !self.options.fullscreen;
                    self.apply_option(Opt::Fullscreen);
                    self.save_options();
                    return;
                }
            }
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::CursorMoved { .. } => self.last_input = Instant::now(),
            WindowEvent::Focused(false) => {
                self.pressed.clear();
                (self.shift, self.ctrl, self.alt) = (false, false, false);
            }
            _ => {}
        }
        // 面板打开时，事件先给面板；开关面板的键例外（用来关面板）。
        if self.panel_open
            && let (Some(state), Some(window)) = (self.egui_state.as_mut(), self.window.as_ref())
        {
            let panel_key = self.options.bind(Act::ShaderPanel);
            let is_f7 = matches!(&event, WindowEvent::KeyboardInput { event, .. } if matches!(event.physical_key, PhysicalKey::Code(c) if Bind::Key(c) == panel_key));
            let r = state.on_window_event(window, &event);
            let input_event = matches!(
                event,
                WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::CursorMoved { .. } | WindowEvent::Ime(_)
            );
            if !is_f7 && (r.consumed || input_event) {
                return;
            }
        }
        // 界面事件和模组界面在前（mod-client-events D3）
        if self.ui_input(&event, |a| a.menu_input(el, &event) || a.death_input(&event) || a.modes_input(&event) || a.chat_input(&event) || a.sign_input(&event) || a.page_input(&event) || a.screen_input(&event) || a.map_input(&event)) {
            return;
        }
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => {
                if let Some(r) = self.renderer.as_mut() {
                    r.resize((size.width, size.height));
                }
                if let Some(g) = self.gui.as_mut() {
                    g.resize(size.width.max(1), size.height.max(1));
                }
            }
            WindowEvent::Focused(false) => {
                self.set_grab(false);
                self.camera.release_all();
                // 切出去就暂停（pauseOnLostFocus）
                if self.in_world && !self.automated && self.menu.is_none() && !self.screen_open() && !self.panel_open {
                    self.pause();
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } if !self.grabbed => self.set_grab(true),
            WindowEvent::MouseInput { state, button, .. } => self.bind_event(Bind::Mouse(mouse_number(button)), state == ElementState::Pressed, false),
            WindowEvent::MouseWheel { delta, .. } if self.grabbed => {
                // ScrollWheelHandler：攒够一格才换；反方向时重新攒
                let y = wheel(&self.options, &delta);
                if y.signum() != self.wheel_acc.signum() {
                    self.wheel_acc = 0.0;
                }
                self.wheel_acc += y;
                let n = self.wheel_acc.trunc();
                self.wheel_acc -= n;
                // 原版 Inventory.swapPaint：向上滚 = 前一格，一次最多一格。
                // 沉浸原油 SneakScrollHandler：潜行时拿着投影仪，滚轮转投影
                if n != 0.0
                    && self.camera.keys.shift
                    && let Some(k) = projector::sneak_scroll(&mut Port::new(&mut self.camera.game, &mut WorldEdit(&mut self.streamer, &self.lod)), n as f32)
                {
                    (self.camera.say, self.camera.say_args) = (Some(k), Vec::new());
                    return;
                }
                let to = (self.camera.guns.heading(&self.camera.game.inv) as i32 - n.signum() as i32 * (n != 0.0) as i32).rem_euclid(9) as usize;
                self.hotbar(to);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else { return };
                let down = event.state == ElementState::Pressed;
                if code == KeyCode::Escape {
                    if down && !event.repeat && self.in_world {
                        self.camera.eff.reset();
                        self.pause();
                        self.update_cursor();
                    }
                    return;
                }
                self.bind_event(Bind::Key(code), down, event.repeat);
            }
            _ => {}
        }
    }

    /// 退出时收尾。
    fn leave(&mut self) {
        // 存档，等后台写完再走。物品栏开着就先关掉（手上拿的东西放回去）。
        if self.gui.as_ref().is_some_and(|g| g.screen.is_some()) {
            self.close_screen();
        }
        self.close_page();
        self.end_session();
        beside_play::clean();
        self.save_options();
        // 退出时自动保存光影设置。
        if let Some(r) = self.renderer.as_mut()
            && let Ok(Ok(s)) = r.post(|p| serde_json::to_string_pretty(&p.to_json()))
        {
            save_last_preset(&paths::presets(), self.automated, self.args.preset.as_deref(), &s);
        }
        self.packs.close();
        self.renderer = None;
        self.window = None;
    }
}

/// 退出时把光影设置存成 `dir` 下的"上次"预设。只读不写的情况：带了 `--preset`（读的是那个预设），
/// 以及自动运行（跑分、自测、屏幕外），自动运行不碰用户的文件。返回写没写。
fn save_last_preset(dir: &std::path::Path, automated: bool, preset: Option<&str>, json: &str) -> bool {
    if automated || preset.is_some() {
        return false;
    }
    let _ = std::fs::create_dir_all(dir);
    std::fs::write(dir.join(format!("{LAST_PRESET}.json")), json).is_ok()
}

/// 搜索页里，鼠标悬停在网格中有物品的格子时数字键做 SWAP，否则数字进搜索框（这里简化为：悬停在任何格子上就 SWAP）。
fn sc_hover_grid(_sc: &gui::screen::Screen) -> bool {
    true
}

/// 窗户试玩的一步：`Place(快捷栏第几格, 放到哪格)`、`Use(空手右键哪格)`、`Dig(快捷栏第几格, 挖哪格)`、换生存模式。
#[derive(Clone, Copy)]
enum PlayDo {
    Place(usize, glam::IVec3),
    Use(glam::IVec3),
    Dig(usize, glam::IVec3),
    Survival,
}

/// 窗户试玩的进度。
struct WinPlay {
    script: Vec<PlayDo>,
    /// 下一步是第几步。
    at: usize,
    /// 上次走的是第几刻（一刻只走一次）。
    last: u64,
    /// 正按着的左键：(第几刻按下的, 挖哪格)，按到那格变了为止。右键在同一次里按下松开，不记在这里。
    held: Option<(u64, glam::IVec3)>,
    /// 挖之前那格是什么。
    was: world::BlockId,
    /// 全部做完的那一刻。
    done: Option<u64>,
    /// 已经要过截图了。
    shot: bool,
    /// 出了几处错（缺物品、挖不掉、步骤名不认得）；配 `--out` 截完图时不是 0 就以退出码 1 退出。
    errors: u32,
}

/// run\screenshots\年-月-日_时.分.秒.png，重名加 _1、_2……
fn new_shot_path() -> (std::path::PathBuf, String) {
    let dir = &paths::screenshots();
    let _ = std::fs::create_dir_all(dir);
    let [y, mo, d, h, mi, s] = save::local_time(SystemTime::now());
    let base = format!("{y:04}-{mo:02}-{d:02}_{h:02}.{mi:02}.{s:02}");
    let name = (0..).map(|i| if i == 0 { format!("{base}.png") } else { format!("{base}_{i}.png") }).find(|n| !dir.join(n).exists()).unwrap();
    (dir.join(&name), name)
}

fn write_shot(path: &std::path::Path, s: &gfx::Shot) -> Result<(), Box<dyn std::error::Error>> {
    let mut e = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path)?), s.width, s.height);
    e.set_color(png::ColorType::Rgb);
    e.set_depth(png::BitDepth::Eight);
    e.write_header()?.write_image_data(&s.rgb)?;
    Ok(())
}

/// 鼠标键编号（和原版一样：0 左 1 右 2 中 3 后退 4 前进）。
fn mouse_number(b: MouseButton) -> u16 {
    match b {
        MouseButton::Left => 0,
        MouseButton::Right => 1,
        MouseButton::Middle => 2,
        MouseButton::Back => 3,
        MouseButton::Forward => 4,
        MouseButton::Other(n) => n,
    }
}

/// 滚了几格（MouseHandler.onScroll：离散滚动只看方向，再乘灵敏度）。
fn wheel(o: &Options, d: &winit::event::MouseScrollDelta) -> f64 {
    let y = match d {
        winit::event::MouseScrollDelta::LineDelta(_, y) => *y as f64,
        winit::event::MouseScrollDelta::PixelDelta(p) => p.y / 40.0,
    };
    (if o.discrete_scroll && y != 0.0 { y.signum() } else { y }) * o.wheel_sensitivity
}

/// 后台读标题画面的全景图（6 张 1024²，每张一个线程）。
fn load_panorama(index: Option<assets::AssetIndex>, tx: std::sync::mpsc::Sender<gfx::Panorama>) {
    let Some(index) = index else { return };
    std::thread::spawn(move || {
        let faces = std::thread::scope(|s| {
            // 顺序 +X −X +Y −Y +Z −Z
            let t = [1, 3, 5, 4, 0, 2].map(|i| {
                let index = &index;
                s.spawn(move || index.texture(&format!("gui/title/background/panorama_{i}")))
            });
            t.map(|t| t.join().ok().flatten())
        });
        let size = faces[0].as_ref().map_or(0, |f| f.width);
        if size > 0 && faces.iter().all(|f| f.as_ref().is_some_and(|f| f.width == size && f.height == size)) {
            // 上下翻转（CubeMapTexture 的 copyRect swapY）
            let flip = |f: Option<assets::Rgba>| f.unwrap().pixels.chunks_exact(size as usize * 4).rev().flatten().copied().collect();
            let _ = tx.send(gfx::Panorama { size, faces: faces.map(flip) });
        }
    });
}

/// 画面用的世界视图（准星、相机碰撞、方块实体的模型）：只读副本递过来的那一份，服务端刚改的要等
/// [`App::deliver_chunks`] 之后才看得到。
struct WorldView<'a>(&'a Streamer);

/// 局域网来客最多看多远：仓库按圆加载，圆角的方要比它小一圈，同 `server::dedicated`。
fn guest_view(s: &Streamer) -> i32 {
    (s.view() - 1).max(2)
}

/// 能改方块的世界视图（交互用）。
pub(crate) struct WorldEdit<'a>(pub(crate) &'a mut Streamer, pub(crate) &'a LodStreamer);

impl sim::Blocks for WorldEdit<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> world::BlockId {
        if !self.0.height().contains(y) {
            return world::AIR;
        }
        self.0.block(x, y, z).unwrap_or(world::AIR)
    }

    fn height(&self) -> world::LevelHeight {
        self.0.height()
    }

    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.0.column_loaded(x, z)
    }

    fn ceiling(&self, x: i32, z: i32) -> Option<i32> {
        Some(self.1.ceiling(x, z)?.max(self.0.edit_top(x, z) + 1))
    }
}

/// `guns:` 视图里写的 shot=。
fn guns_shot(m: Option<&str>) -> Option<u64> {
    m?.strip_prefix("guns:")?.split(',').find_map(|w| w.strip_prefix("shot="))?.parse().ok()
}

impl interact::EditWorld for WorldEdit<'_> {
    fn apply(&mut self, list: &[([i32; 3], world::BlockId)]) -> bool {
        self.0.set_blocks(list)
    }

    fn light(&self, p: glam::IVec3) -> [u8; 2] {
        let (s, b) = self.0.light_at(p.x, p.y, p.z);
        [s, b]
    }

    fn growing(&self, cx: i32, cz: i32) -> u128 {
        self.0.growing(cx, cz)
    }

    fn growing_cells(&self, cx: i32, cz: i32) -> Option<&world::growing::Growing> {
        self.0.growing_cells(cx, cz)
    }

    fn terrain(&self) -> Option<&world::terrain_gen::Terrain> {
        Some(self.0.terrain())
    }

    fn column(&self, cx: i32, cz: i32) -> Option<std::sync::Arc<world::Column>> {
        self.0.column(cx, cz)
    }

    fn peek(&self, cx: i32, cz: i32) -> Option<std::sync::Arc<world::Column>> {
        self.0.peek(cx, cz)
    }

    fn roof(&self, x: i32, z: i32) -> i32 {
        self.0.roof(x, z)
    }

    fn climate(&self, x: i32, z: i32) -> world::climate::Climate {
        self.0.climate(x, z)
    }

    fn is_biome(&self, p: glam::IVec3, name: &str) -> Option<bool> {
        self.0.is_biome(p, name)
    }

    fn biomes(&self, x: i32, z: i32) -> Option<u16> {
        self.0.biomes(x, z)
    }

    fn nests(&self, cx: i32, cz: i32) -> Vec<glam::IVec3> {
        self.0.nests(cx, cz)
    }
}

/// 准星贴图（gui/sprites/hud/crosshair.png）。
/// 进程开始的时候（准星转圈这种按真实时间走的动画用）。
static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
static CROSSHAIR: world::swap::Swap<assets::Rgba> = world::swap::Swap::new();
/// 裂纹贴图 destroy_stage_0..9 在贴图数组里的第一层。
const CRACK_LAYER: u32 = 0;

impl sim::Blocks for WorldView<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> world::BlockId {
        if !self.0.height().contains(y) {
            return world::AIR;
        }
        self.0.mesh.block(x, y, z).unwrap_or(world::AIR)
    }

    fn height(&self) -> world::LevelHeight {
        self.0.height()
    }

    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.0.mesh.has_column(x >> 4, z >> 4)
    }
}

/// 从原版 jar 读草方块的贴图和草色（组成材质表）和 Steve 皮肤。找不到 jar 时地形退回纯色、不画玩家。
/// 原版主世界的环境数据（从 jar 读一次）。
struct VanillaEnv {
    day: timeline::Timeline,
    base: std::collections::HashMap<String, [f32; 4]>,
}

static VANILLA_ENV: std::sync::OnceLock<VanillaEnv> = std::sync::OnceLock::new();

/// 按当前世界时间求原版环境属性，排列见 prelude.wgsl 的 Frame.env。
fn vanilla_attrs(ticks: f64, render_distance_blocks: f32, reach: f32) -> [[f32; 4]; 12] {
    let mut a = [[0.0f32; 4]; 12];
    let Some(env) = VANILLA_ENV.get() else { return a };
    let t = ticks.floor() as i64;
    let base = |k: &str, d: [f32; 4]| env.base.get(k).copied().unwrap_or(d);
    let ev = |k: &str, d: [f32; 4]| env.day.eval(&format!("visual/{k}"), base(&format!("visual/{k}"), d), t);
    let white = [1.0, 1.0, 1.0, 1.0];
    a[0] = ev("sky_color", white);
    a[1] = ev("fog_color", white);
    a[2] = ev("cloud_color", white);
    a[3] = ev("sky_light_color", white);
    a[4] = ev("ambient_light_color", [0.0, 0.0, 0.0, 1.0]);
    a[5] = ev("block_light_tint", [1.0, 216.0 / 255.0, 140.0 / 255.0, 1.0]);
    a[6] = ev("sunrise_sunset_color", [0.0; 4]);
    a[7] = [ev("sky_light_factor", [1.0, 0.0, 0.0, 0.0])[0], ev("star_brightness", [0.0; 4])[0], base("visual/cloud_height", [192.33, 0.0, 0.0, 0.0])[0], 1.4];
    let phase = (t.div_euclid(24000)).rem_euclid(8) as f32;
    a[8] = [ev("sun_angle", [0.0; 4])[0], ev("moon_angle", [0.0; 4])[0], ev("star_angle", [0.0; 4])[0], phase];
    a[9] = [ev("fog_start_distance", [0.0; 4])[0], ev("fog_end_distance", [1024.0, 0.0, 0.0, 0.0])[0], ev("sky_fog_end_distance", [512.0, 0.0, 0.0, 0.0])[0], ev("cloud_fog_end_distance", [2048.0, 0.0, 0.0, 0.0])[0]];
    a[10] = [render_distance_blocks, 0.5, reach, 0.0];
    a
}

/// 原版 SkyRenderer：Ry(-90°)·Rx(角度) 作用在 (0,1,0) 上 → (-sin a, cos a, 0)。
fn celestial_dir(angle_deg: f32) -> [f32; 3] {
    let a = angle_deg.to_radians();
    [-a.sin(), a.cos(), 0.0]
}

/// CC 电脑的界面这一帧做的事交出去。
fn cc_send(c: &mut home::cc::CcPage, game: &mut game::Game, w: &mut dyn interact::EditWorld) {
    let mut port = Port::new(game, w);
    for input in std::mem::take(&mut c.sent) {
        port.ui(UiAct::Cc { id: c.id, input });
    }
}

/// 本地玩家的档案：登录了是账号的角色，没登录是离线的。
fn who(login: &account::Login) -> protocol::GameProfile {
    login.account().map_or_else(|| protocol::GameProfile::offline(sim::hooks::command::PLAYER_NAME), |a| a.profile.clone())
}

/// 自动测试不碰用户的账号和皮肤缓存，用临时目录里的。
fn test_file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("rmc-test-client-{}", std::process::id())).join(name)
}

/// 开窗口之前在后台读好的东西。
#[derive(Default)]
struct Loaded {
    herd: Option<(mobs::Herd, gfx::MobModels)>,
    terrain: gfx::TerrainAssets,
    /// 默认皮肤：贴图名 → 贴图。
    skins: HashMap<String, Arc<account::Image>>,
    animations: Vec<assets::bake::Animation>,
}

/// 把烘焙结果交给 world（网格化要用），显卡要的那份另外返回。
fn terrain_assets(layers: Vec<Vec<u8>>, big: Vec<Vec<u8>>) -> gfx::TerrainAssets {
    let v = world::visual::visuals();
    let materials = v.materials.iter().map(|m| gfx::Material { base: m.base, overlay: m.overlay, flags: m.flags, tint: m.tint }).collect();
    let quads = unsafe { std::slice::from_raw_parts(v.quads.as_ptr().cast::<u8>(), std::mem::size_of_val(&v.quads[..])) }.to_vec();
    gfx::TerrainAssets { layers, big, materials, quads }
}

fn load_assets(jar: Option<&std::path::Path>) -> Loaded {
    let Some(path) = assets::find_jar(jar) else {
        eprintln!("找不到原版客户端 jar，地形先用纯色（可以用 --jar 指定）");
        return Loaded { terrain: terrain_assets(Vec::new(), Vec::new()), ..Default::default() };
    };
    let load = || -> Result<Loaded, assets::Error> {
        let t = Instant::now();
        let mut jar = assets::Jar::open(&path)?;
        let looks = packswap::first_bake(&mut jar)?;
        let (terrain, animations) = looks.install(true);
        // 下面这些取出来以后一直留着，或者只在启动时读一次：不跟着资源包走，一律用官方的
        let mut jar = jar.with_packs(Default::default());
        // 原版天空用的贴图：取出来放到 shaders/vanilla/，光影模块用 //! load 读。
        let out_dir = paths::shaders().join("vanilla");
        let _ = std::fs::create_dir_all(&out_dir);
        let mut extracted = 0;
        for (src, dst) in [
            ("environment/celestial/sun.png", "sun.png"),
            ("environment/clouds.png", "clouds.png"),
            ("environment/celestial/moon/full_moon.png", "moon_0.png"),
            ("environment/celestial/moon/waning_gibbous.png", "moon_1.png"),
            ("environment/celestial/moon/third_quarter.png", "moon_2.png"),
            ("environment/celestial/moon/waning_crescent.png", "moon_3.png"),
            ("environment/celestial/moon/new_moon.png", "moon_4.png"),
            ("environment/celestial/moon/waxing_crescent.png", "moon_5.png"),
            ("environment/celestial/moon/first_quarter.png", "moon_6.png"),
            ("environment/celestial/moon/waxing_gibbous.png", "moon_7.png"),
        ] {
            let p = out_dir.join(dst);
            if !p.exists()
                && let Ok(bytes) = jar.read(&format!("assets/minecraft/textures/{src}"))
            {
                match std::fs::write(&p, bytes) {
                    Ok(()) => extracted += 1,
                    // 程序装在不能写的目录里时会这样，天空会是黑的
                    Err(e) => world::log::warn(format!("天空贴图写不进 {}：{e}", p.display())),
                }
            }
        }
        if extracted > 0 {
            println!("取出原版天空贴图 {extracted} 张到 {}", out_dir.display());
        }
        // 8 个月相拼成 4×2 图集（老版本原版 moon_phases.png 的排法：上排 0..3，下排 4..7）。
        let atlas = out_dir.join("moon_phases.png");
        if !atlas.exists() {
            let mut tiles = Vec::new();
            for i in 0..8 {
                if let Ok(t) = jar.texture(&format!(
                    "environment/celestial/moon/{}",
                    ["full_moon", "waning_gibbous", "third_quarter", "waning_crescent", "new_moon", "waxing_crescent", "first_quarter", "waxing_gibbous"][i]
                )) {
                    tiles.push(t);
                }
            }
            if tiles.len() == 8 {
                let (tw, th) = (tiles[0].width, tiles[0].height);
                let (w, h) = (tw * 4, th * 2);
                let mut px = vec![0u8; (w * h * 4) as usize];
                for (i, t) in tiles.iter().enumerate() {
                    let (ox, oy) = ((i as u32 % 4) * tw, (i as u32 / 4) * th);
                    for y in 0..th.min(t.height) {
                        for x in 0..tw.min(t.width) {
                            let s = ((y * t.width + x) * 4) as usize;
                            let d = (((oy + y) * w + ox + x) * 4) as usize;
                            px[d..d + 4].copy_from_slice(&t.pixels[s..s + 4]);
                        }
                    }
                }
                let _ = assets::write_png(&atlas, w, h, &px);
            }
        }

        // 太阳 + 8 个月相拼成一张（给“原版天空”模块）：太阳在 (0,0)，月相 i 在 (32 + (i%4)·32, (i/4)·32)。
        let cel = out_dir.join("celestial.png");
        if !cel.exists()
            && let Ok(sun) = jar.texture("environment/celestial/sun")
        {
            let (w, h) = (32 + 128u32, 64u32);
            let mut px = vec![0u8; (w * h * 4) as usize];
            let mut blit = |t: &assets::Rgba, ox: u32, oy: u32| {
                for y in 0..32 {
                    for x in 0..32 {
                        // 不是 32×32 时按最近点缩放。
                        let sx = x * t.width / 32;
                        let sy = y * t.height / 32;
                        let s = ((sy * t.width + sx) * 4) as usize;
                        let d = (((oy + y) * w + ox + x) * 4) as usize;
                        px[d..d + 4].copy_from_slice(&t.pixels[s..s + 4]);
                    }
                }
            };
            blit(&sun, 0, 0);
            let names = ["full_moon", "waning_gibbous", "third_quarter", "waning_crescent", "new_moon", "waxing_crescent", "first_quarter", "waxing_gibbous"];
            let mut ok = true;
            for (i, n) in names.iter().enumerate() {
                match jar.texture(&format!("environment/celestial/moon/{n}")) {
                    Ok(t) => blit(&t, 32 + (i as u32 % 4) * 32, (i as u32 / 4) * 32),
                    Err(_) => ok = false,
                }
            }
            if ok {
                let _ = assets::write_png(&cel, w, h, &px);
            }
        }
        // 原版星空数据（每次启动重算，很快）。
        {
            let list = stars::generate();
            let (w, h, px) = stars::data_texture(&list);
            let _ = assets::write_png(&out_dir.join("stars.png"), w, h, &px);
        }

        // 原版环境：主世界维度的基础属性 + 日夜时间线。
        let read_json = |jar: &mut assets::Jar, p: &str| jar.read(p).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
        if let (Some(dim), Some(day)) = (read_json(&mut jar, "data/minecraft/dimension_type/overworld.json"), read_json(&mut jar, "data/minecraft/timeline/day.json")) {
            let mut base = std::collections::HashMap::new();
            if let Some(a) = dim.get("attributes").and_then(|a| a.as_object()) {
                for (k, v) in a {
                    let k = k.trim_start_matches("minecraft:").to_string();
                    if let Some(c) = v.as_str().and_then(timeline::parse_color) {
                        base.insert(k, c);
                    } else if let Some(f) = v.as_f64() {
                        base.insert(k, [f as f32, 0.0, 0.0, 0.0]);
                    }
                }
            }
            if let Some(t) = timeline::Timeline::parse(&day) {
                let _ = VANILLA_ENV.set(VanillaEnv { day: t, base });
            }
        }

        // 原版的 18 套默认皮肤（64×64）
        let skin = |name: String| {
            let i = jar.texture(&name).ok().filter(|i| i.width == 64 && i.height == 64)?;
            Some((name, Arc::new(account::Image { width: i.width, height: i.height, pixels: i.pixels })))
        };
        let skins: HashMap<_, _> = skins::default_names().into_iter().filter_map(skin).collect();
        if skins.is_empty() {
            eprintln!("读不到默认皮肤，第三人称不画玩家");
        }
        println!("从 {} 读取原版资源：{:.1} ms", path.display(), t.elapsed().as_secs_f32() * 1000.0);
        Ok(Loaded { herd: Some(mobs::Herd::load_shared()), terrain, skins, animations })
    };
    match load() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("读取原版贴图失败（{e}），地形先用纯色");
            Loaded { terrain: terrain_assets(Vec::new(), Vec::new()), ..Default::default() }
        }
    }
}

fn main() {
    let process_start = Instant::now();
    if let Err(e) = logfile::init() {
        eprintln!("{e}");
        std::process::exit(1);
    }
    // 收输入的线程也不能落到小核上
    let topo = jobs::topology();
    jobs::pin_current_thread(&topo, &topo.performance);
    if let Err(e) = front::run(move |line| client(line, process_start)) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

/// 整个客户端，在逻辑线程上（openspec 变更 render-thread，design.md D8）：`thread_local!` 存的东西、JVM、声音都只在这一条线程上用。
fn client(line: front::Line, process_start: Instant) -> Result<(), String> {
    profile::init();
    // 目录要在读模组之前定下来
    paths::init()?;
    // 模组（modlist::ALL）：初始化、建注册表并冻结，必须是第一件碰注册表的事（design.md D3）；模组列表有错就不启动
    let only = mods_arg();
    let only: Option<Vec<&str>> = match only.as_deref().map(parse_mods).transpose() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("模组加载失败：{e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = hooks::load(&paths::rules(), only.as_deref()).and_then(|()| modconfig::load()) {
        eprintln!("模组加载失败：{e}");
        std::process::exit(1);
    }
    if map::tool::run(|| {
        let a = load_assets(None).terrain;
        [a.layers.into(), a.big.into()]
    }) {
        return Ok(());
    }
    let args = parse_args();
    paths::set_jar(args.jar.clone());
    let asset_index = assets::find_jar(args.jar.as_deref()).and_then(|j| assets::AssetIndex::find(&j));

    let topo = jobs::topology();
    jobs::pin_current_thread(&topo, &topo.performance);
    let pools = Arc::new(jobs::build_pools(&topo));
    println!(
        "CPU：大核逻辑线程 {}，小核 {}（{}）；fast 池 {} 线程，background 池 {} 线程",
        topo.performance.len(),
        topo.efficiency.len(),
        if topo.detected { "已识别" } else { "未识别，全部当大核" },
        pools.fast_threads,
        pools.background_threads
    );

    // 基准、自测、屏幕外运行默认不碰存档和设置，直接进世界（--ui-test 菜单页面除外）。
    let automated = args.bench.is_some() || args.test_walk || args.test_edit || args.ui_test.is_some() || (args.offscreen && !args.normal);
    let mut options = if automated { Options::default() } else { Options::load() };
    packs_view::prepare(&args, &mut options);
    if packswap::at_start(&mut options) && !automated {
        options.save();
    }
    let assets = {
        let jar = args.jar.clone();
        std::thread::spawn(move || load_assets(jar.as_deref()))
    };
    modkeys::apply(&mut options, modapi::client::ClientContent::of(&hooks::shared()));
    options.map.minimap &= args.minimap;
    if let Some(f) = args.fov {
        options.fov = f as i32;
    }
    let (view, lod_levels) = (args.view.unwrap_or(options.render_distance).max(2), args.lod.unwrap_or(options.levels()));
    player_model::OUTER_LAYERS.store(options.model_mask(), std::sync::atomic::Ordering::Relaxed);
    let menu_test = args.ui_test.as_deref().is_some_and(|m| Page::parse(m).is_some() || m == "ui-play:config" || parity_play::from_title(Some(m)) || account_play::is_view(Some(m)) || multiplayer_play::is_view(Some(m)) || accept_play::is_menu_view(Some(m)));
    let direct = !menu_test && (automated || args.world.is_some() || args.start.is_some());
    let (ptx, panorama) = std::sync::mpsc::channel();
    if !direct || !automated {
        load_panorama(asset_index.clone(), ptx);
    }
    let streamer = Streamer::new(Arc::new(world::terrain_gen::Terrain::flat()), view, pools.clone());
    let lod = LodStreamer::new(Arc::new(world::terrain_gen::Terrain::flat()), ((view - 1) * 16) as f32, lod_levels, pools.clone());
    let fx = fx::Fx::new(sound::Sounds::new(asset_index, &options));
    let occlusion = args.occlusion;
    let bench = args.bench.is_some();
    let seed = args.seed;
    let mut app = App {
        args,
        options,
        automated,
        packs: Default::default(),
        swap: Default::default(),
        packs_play: None,
        wardrobe: None,
        own_skin: None,
        looks: Default::default(),
        pools,
        view,
        lod_levels,
        in_world: false,
        world_name: String::new(),
        seed,
        menu: None,
        panorama,
        spin: 0.0,
        pressed: HashSet::new(),
        hide_gui: false,
        wheel_acc: 0.0,
        music_acc: 0.0,
        ui: Default::default(),
        ui_acc: 0.0,
        page_frames: 0,
        last_input: Instant::now(),
        latency: Default::default(),
        next_frame: Instant::now(),
        cursor: Default::default(),
        ime_on: false,
        load_from: None,
        process_start,
        topo,
        streamer,
        save: None,
        bare: Vec::new(),
        herd: None,
        maps: Default::default(),
        map: Default::default(),
        last_save: Instant::now(),
        lod,
        assets: Some(assets),
        animations: Vec::new(),
        anim_tick: 0,
        glass: Default::default(),
        tint: Default::default(),
        window: None,
        renderer: None,
        camera: Controller::new(glam::DVec3::ZERO, GameMode::Creative),
        walk_start: None,
        flight: None,
        walk_ticks: 0,
        shot_asked: false,
        walk_max_dt: 0.0,
        frozen_cull: None,
        occlusion,
        grabbed: false,
        pending: Default::default(),
        line,
        moved: [0.0; 2],
        linger: Default::default(),
        last_col: (i32::MIN, 0),
        far: far::Far::default(),
        shown_tick: u64::MAX,
        light_window: 0,
        stats: FrameStats::with_capacity(if bench { 200_000 } else { 0 }),
        turn_acc: (0.0, 0.0, 0.0, 0.0, 0, 0),
        last_frame: None,
        last_sim: None,
        first_present: None,
        load_done: None,
        bench: BenchPhase::Loading,
        title_timer: Instant::now(),
        title_frames: 0,
        startup_ms: 0.0,
        enter: None,
        ready_at: None,
        enter_ms: 0.0,
        error: None,
        egui_ctx: egui::Context::default(),
        egui_state: None,
        panel_open: false,
        panel: panel::PanelState { preset_name: "我的光影".into(), message: String::new() },
        app_start: Instant::now(),
        flicker: (0.0, i64::MIN, 0x9E37_79B9_7F4A_7C15),
        rain_fog: 0.0, fells: Default::default(), tread: Default::default(), ships: Default::default(), ship_bench: None,
        edit_test: (0, 0.0, 0.0, None),
        eff_test: None,
        win_play: None,
        ent_play: None,
        eat_play: None,
        bridge_play: None,
        effects_play: None,
        be_play: None,
        fluid_play: None,
        action_play: None,
        ai_play: None,
        worldgen_play: None,
        terrain_play: None,
        beside_play: None,
        structure_view: None,
        commands_terrain: None,
        roofs: None,
        shader_switch: None,
        inter_play: None,
        cmd_play: None,
        ui_play: None,
        options_play: None,
        parity_play: None,
        account_play: None,
        multiplayer_play: None,
        accept_play: None,
        home_open: None,
        jitter_index: 0,
        fx,
        gui: None,
        manual: None,
        shift: false,
        ctrl: false,
        alt: false,
        show_fps: false,
        debug_used: false,
        fps_shown: 0.0,
        gpu_shown: 0.0,
    };

    if direct {
        let enter_t = Instant::now();
        let name = app.args.world.clone().unwrap_or_else(|| DEFAULT_WORLD.into());
        let saved = app.args.world.is_some() || !automated;
        let loaded = if app.args.server_thread {
            None
        } else if saved {
            let t = Instant::now();
            match save::open(&paths::saves(),&name) {
                Ok(l) => {
                    let n: usize = l.edits.values().map(|e| e.len()).sum();
                    println!("世界「{name}」：{}，改过的方块 {n} 个，{:.1} ms", if l.world.is_some() { "读档" } else { "新建" }, t.elapsed().as_secs_f64() * 1000.0);
                    Some(l)
                }
                Err(e) => {
                    eprintln!("存档打不开：{e}");
                    std::process::exit(1);
                }
            }
        } else {
            None
        };
        let opened = if app.args.server_thread { app.start_beside(None, saved.then_some(name.as_str())) } else { app.start_world(loaded, None, &name) };
        if let Err(e) = opened {
            eprintln!("世界打不开：{e}");
            std::process::exit(1);
        }
        if let Err(e) = app.terrain_view_start() {
            eprintln!("原版地形视图：{e}");
            std::process::exit(1);
        }
        if let Err(e) = app.structure_view_start() {
            eprintln!("结构视图：{e}");
            std::process::exit(1);
        }
        if let Err(e) = app.commands_terrain_start() {
            eprintln!("地形命令视图：{e}");
            std::process::exit(1);
        }
        if let Err(e) = app.roofs_start() {
            eprintln!("屋顶视图：{e}");
            std::process::exit(1);
        }
        if let Err(e) = app.shader_view_start() {
            eprintln!("光影包视图：{e}");
            std::process::exit(1);
        }
        app.enter = Some((enter_t.elapsed().as_secs_f32() * 1000.0, Instant::now()));
    }

    app.ui_play_start();
    app.parity_play_start();
    app.beside_play_start();
    app.account_play_start();
    app.multiplayer_play_start();
    app.accept_play_start();
    if app.args.test_mouse
        && let Some(p) = app.line.proxy()
    {
        latency::test_mouse(p);
    }
    app.run();
    app.error.take().map_or(Ok(()), Err)
}

#[cfg(test)]
mod mods_arg_tests {
    use super::parse_mods;

    #[test]
    fn empty_list_is_an_error() {
        assert_eq!(parse_mods("incontrol, mcwwindows ,"), Ok(vec!["incontrol", "mcwwindows"]));
        assert!(parse_mods("").is_err());
        assert!(parse_mods(" , ").is_err());
    }
}

#[cfg(test)]
mod last_preset_tests {
    use super::*;

    /// 测完删掉临时目录（失败也删）。
    struct TempDir(std::path::PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// docs/待办.md 4.9：自动运行退出时不写"上次"；正常玩、没带 --preset 才写；带了 --preset 不写。
    #[test]
    fn save_on_exit_only_when_playing_without_preset() {
        let tmp = TempDir(std::env::temp_dir().join(format!("rmc-test-{}-preset", std::process::id())));
        let _ = std::fs::remove_dir_all(&tmp.0);
        let dir = tmp.0.join("presets");
        let last = dir.join(format!("{LAST_PRESET}.json"));

        // 自动运行（跑分、自测、屏幕外），没带 --preset：不建文件。
        assert!(!save_last_preset(&dir, true, None, "{\"a\":1}"));
        assert!(!last.exists(), "自动运行退出时写了 {}", last.display());
        assert!(!dir.exists(), "自动运行退出时建了 {}", dir.display());

        // 带了 --preset：只读不写，自动运行与否都一样。
        assert!(!save_last_preset(&dir, false, Some("上次"), "{\"a\":2}"));
        assert!(!save_last_preset(&dir, true, Some("别的"), "{\"a\":3}"));
        assert!(!last.exists(), "带了 --preset 还写了 {}", last.display());
        assert!(!dir.exists(), "带了 --preset 还建了 {}", dir.display());

        // 正常玩、没带 --preset：写出 上次.json，内容就是传进来的。
        assert!(save_last_preset(&dir, false, None, "{\"a\":4}"));
        assert_eq!(std::fs::read_to_string(&last).unwrap(), "{\"a\":4}");
    }
}
