//! 资源包：设置里选了哪些（openspec 变更 texture-packs-out），开着游戏怎么换上（design.md D4）。
//!
//! 换的次序：后台把贴图和外观烘焙好 → 停下派网格任务，等在途的收完 → 一帧里把外观表、显卡上的贴图、
//! 界面图标全部换掉，网格从头做。网格里存的是外观的编号，新旧混在一起会画错，所以要先等收完。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

use assets::packs::{self, Compat, Pack, Selection, VANILLA};

use crate::options::Options;
use crate::{App, CROSSHAIR, entities, particles, terrain_assets};

/// 截图视图用别的文件夹（`packs_view.rs`），不碰玩家的。
pub static OTHER_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// 放资源包的文件夹。
pub fn dir() -> PathBuf {
    OTHER_DIR.get().cloned().unwrap_or_else(|| crate::paths::resource_packs())
}

/// 设置里的次序补上"默认"（没写就是最下面）；最下面的在最前。
fn full(list: &[String]) -> Vec<String> {
    let mut v = list.to_vec();
    if !v.iter().any(|i| i == VANILLA) {
        v.insert(0, VANILLA.into());
    }
    v
}

/// 设置里选中的，最上面的在最前。
pub fn top_first(o: &Options) -> Vec<String> {
    let mut v = full(&o.resource_packs);
    v.reverse();
    v
}

/// 从设置里去掉用不了的（`Options.loadSelectedResourcePacks`）。返回设置改了没有。
pub fn check(o: &mut Options, found: &[Arc<Pack>]) -> bool {
    let before = (o.resource_packs.clone(), o.incompatible_resource_packs.clone());
    let bad = &mut o.incompatible_resource_packs;
    o.resource_packs.retain_mut(|id| {
        if id == VANILLA {
            return true;
        }
        let Some(p) = found.iter().find(|p| p.id == *id || p.id == format!("file/{id}")) else {
            world::log::warn(format!("设置里的资源包 {id} 已经没有了，去掉"));
            return false;
        };
        let known = bad.contains(id);
        if p.compat != Compat::Compatible && !known {
            world::log::warn(format!("设置里的资源包 {id} 不再兼容，去掉"));
            return false;
        }
        if p.compat == Compat::Compatible && known {
            bad.retain(|b| b != id);
        }
        *id = p.id.clone();
        true
    });
    let mut seen = std::collections::HashSet::new();
    o.resource_packs.retain(|id| seen.insert(id.clone()));
    before != (o.resource_packs.clone(), o.incompatible_resource_packs.clone())
}

/// 界面里选好了（最上面的在最前）：写进设置。和原来一样时什么也不改，返回 false（`Options.updateResourcePacks`）。
pub fn store(o: &mut Options, chosen: &[String], found: &[Arc<Pack>]) -> bool {
    let new: Vec<String> = chosen.iter().rev().cloned().collect();
    if full(&new) == full(&o.resource_packs) {
        return false;
    }
    let bad = |id: &&String| found.iter().any(|p| p.id == **id && p.compat != Compat::Compatible);
    o.incompatible_resource_packs = new.iter().filter(bad).cloned().collect();
    o.resource_packs = new;
    true
}

/// 启动时：照设置选好包。返回设置改了没有。
pub fn at_start(o: &mut Options) -> bool {
    if o.resource_packs.is_empty() {
        return false;
    }
    let found = packs::discover(&dir());
    let changed = check(o, &found);
    packs::set_active(Selection::pick(&top_first(o), &found));
    changed
}

/// 烘焙好、还没换上的外观。
pub struct Looks {
    pub baked: assets::bake::Baked,
    pub kinds: particles::Kinds,
    pub crosshair: Option<crate::hud_options::Crosshair>,
    /// 动物的模型和贴图。只有换包时、动物照原版画时才有；启动时另外加载。
    pub mobs: Option<(crate::mobs::Herd, gfx::MobModels)>,
    pub forcefield: Option<assets::Rgba>,
}

impl Looks {
    /// 用 `jar`（带着选中的包）烘焙。
    pub fn bake(jar: &mut assets::Jar) -> Result<Self, assets::Error> {
        let crack: Vec<String> = (0..10).map(|i| format!("block/destroy_stage_{i}")).collect();
        // 层号写死在着色器里（terrain.wgsl 的 WATER_STILL…）：裂纹 0..9，水 10..15，岩浆 16..20，后面是粒子
        let quarters = |n: &str| (0..4).map(|k| format!("block/{n}_flow#{k}")).collect::<Vec<_>>();
        let mut extra = [
            crack,
            vec!["block/water_still".into()],
            quarters("water"),
            vec!["block/water_overlay".into(), "block/lava_still".into()],
            quarters("lava"),
            entities::sprite_names(),
            crate::weather::textures(),
            crate::things::textures(),
            crate::iewire::textures(),
            crate::iedyn::textures(),
        ]
        .concat();
        if let Some(t) = crate::hooks::shared().ext::<modapi::client::baked::WorldTextures>() {
            let new: Vec<String> = t.names().iter().filter(|n| !extra.iter().any(|e| e == *n)).map(|n| n.to_string()).collect();
            extra.extend(new);
        }
        // 命令放的粒子（mod-effects-particles D10）
        let defs = particles::definitions(jar, &crate::hooks::shared());
        extra.extend(particles::textures(&defs, &extra));
        if let Some(m) = modapi::client::item_model::ItemModels::of(&crate::hooks::shared()) {
            world::visual::set_modded(m.names().to_vec());
        }
        let look = modapi::client::foliage::FoliageLook::of(&crate::hooks::shared());
        let baked = assets::bake::bake_with(jar, &extra, &crate::fluid_play::sprites, assets::bake::Foliage { shell: look.shell, sway: look.sway })?;
        debug_assert!(extra[..21].iter().zip(crate::CRACK_LAYER..).all(|(n, i)| baked.extra.get(n).is_some_and(|e| e.0 == i)));
        let kinds = particles::Kinds::new(&crate::hooks::shared(), particles::resolve(&defs, &baked.extra));
        Ok(Self { baked, kinds, crosshair: crate::hud_options::crosshair(jar), forcefield: jar.texture("misc/forcefield").ok(), mobs: None })
    }

    /// 换上各张表。启动时（`first`）先到的算数：已经有人拿后备外观做了东西的话，编号不能再变。
    pub fn install(self, first: bool) -> (gfx::TerrainAssets, Vec<assets::bake::Animation>) {
        let mut b = self.baked;
        // 旗帜这类只由方块实体渲染器画（vanilla-extra-banners design.md D3）
        let states = b.visuals.of_state.len() as world::BlockId;
        b.visuals.hide((0..states).filter(|&id| sim::block_entity::renders_block(id)));
        particles::install(self.kinds);
        if let Some(c) = self.crosshair {
            CROSSHAIR.replace(c);
        }
        if let Some(c) = self.forcefield {
            crate::border::TEXTURE.replace(c);
        }
        if first {
            entities::SPRITES.first(b.extra);
            world::visual::set(b.visuals);
        } else {
            entities::SPRITES.replace(b.extra);
            // 最后换：版本号在这里加一
            world::visual::replace(b.visuals);
        }
        (terrain_assets(b.layers, b.big), b.animations)
    }
}

/// 启动时的烘焙。选着的包让它做不成时，一个也不选再来一次。
pub fn first_bake(jar: &mut assets::Jar) -> Result<Looks, assets::Error> {
    if packs::active().is_empty() {
        return Looks::bake(jar);
    }
    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Looks::bake(jar)));
    match got {
        Ok(Ok(l)) => return Ok(l),
        Ok(Err(e)) => world::log::warn(format!("资源包装不上（{e}），退回一个也不选")),
        Err(_) => world::log::warn("资源包装不上（烘焙中途出错），退回一个也不选"),
    }
    packs::set_active(Selection::default());
    Looks::bake(jar)
}

/// 换包走到哪一步。
#[derive(Default)]
pub struct Swap {
    job: Option<JoinHandle<Result<Looks, String>>>,
    ready: Option<Looks>,
    chosen: Arc<Selection>,
    /// 烘焙的时候又改了选择。
    again: bool,
    /// 要装的服务器的包在哪；装得上的话是哪个，叠在玩家选的上面。
    wanted: Option<PathBuf>,
    server: Option<Arc<Pack>>,
    start: Option<Instant>,
    /// 换完几次了，上一次从点完成到换上用了多少毫秒（视图用）。
    pub done: u32,
    pub took: f32,
}

impl Swap {
    pub fn busy(&self) -> bool {
        self.job.is_some() || self.ready.is_some()
    }

    fn bake(&mut self, jar: Option<PathBuf>) {
        let chosen = self.chosen.clone();
        self.again = false;
        self.ready = None;
        self.job = Some(std::thread::spawn(move || {
            let path = jar.ok_or("找不到原版客户端 jar")?;
            let mut jar = assets::Jar::open(&path).map_err(|e| e.0)?.with_packs(chosen);
            let mut looks = Looks::bake(&mut jar).map_err(|e| e.0)?;
            let hooks = crate::hooks::shared();
            looks.mobs = Some(crate::mobs::Herd::load_from(modapi::client::entity::EntityRenderContent::of(&hooks), Some(&mut jar)));
            Ok(looks)
        }));
    }

    /// 后台做完了没有：None 是还没有。坏包让烘焙中途崩了也算没做成。
    fn poll(&mut self) -> Option<Result<Looks, String>> {
        let job = self.job.take_if(|j| j.is_finished())?;
        Some(job.join().unwrap_or_else(|_| Err("烘焙中途出错".into())))
    }
}

impl App {
    /// 选择界面点了完成。
    pub(crate) fn choose_packs(&mut self, chosen: &[String]) {
        let found = packs::discover(&dir());
        if !store(&mut self.options, chosen, &found) {
            return;
        }
        self.save_options();
        self.reload_packs();
    }

    /// 照设置和服务器要的重新装。
    fn reload_packs(&mut self) {
        let mut s = Selection::pick(&top_first(&self.options), &packs::discover(&dir()));
        s.above.splice(..0, self.swap.server.clone());
        self.swap_packs(s);
    }

    /// 每帧一次：进了要装包的服务器就换上，离开就去掉（`DownloadedPackSource`）。
    pub(crate) fn server_pack_frame(&mut self) {
        let Some(mp) = self.gui.as_mut().and_then(|g| g.multiplayer.as_mut()) else { return };
        let want = mp.wanted_pack();
        if want != self.swap.wanted.as_deref() {
            let had = self.swap.server.take().is_some();
            self.swap.wanted = want.map(Path::to_path_buf);
            self.swap.server = want.and_then(|p| match Pack::open(p) {
                Ok(p) => p.map(Arc::new),
                Err(e) => {
                    world::log::warn(format!("服务器的资源包读不了：{e}"));
                    None
                }
            });
            if had || self.swap.server.is_some() {
                self.reload_packs();
            }
        }
        if self.swap.wanted.is_some()
            && !self.swap.busy()
            && let Some(mp) = self.gui.as_mut().and_then(|g| g.multiplayer.as_mut())
        {
            mp.pack_loaded(self.swap.server.is_some());
        }
    }

    fn swap_packs(&mut self, s: Selection) {
        let w = &mut self.swap;
        w.chosen = Arc::new(s);
        w.start = Some(Instant::now());
        if w.job.is_some() {
            w.again = true;
        } else {
            w.bake(assets::find_jar(self.args.jar.as_deref()));
        }
    }

    /// 每帧开头叫一次。
    pub(crate) fn packs_frame(&mut self) {
        if let Some(got) = self.swap.poll() {
            match got {
                _ if self.swap.again => self.swap.bake(assets::find_jar(self.args.jar.as_deref())),
                Ok(l) => self.swap.ready = Some(l),
                Err(e) if self.swap.chosen.is_empty() => {
                    world::log::warn(format!("重新装载贴图失败，画面照旧：{e}"));
                }
                // 只去掉服务器的，玩家自己选的留着（原版全部去掉）
                Err(e) if self.swap.server.take().is_some() => {
                    world::log::warn(format!("服务器的资源包换不上：{e}"));
                    self.reload_packs();
                }
                Err(e) => {
                    // Minecraft.rollbackResourcePacks：一个也不选，再来一次
                    world::log::warn(format!("资源包换不上（{e}），退回一个也不选"));
                    self.options.resource_packs.clear();
                    self.options.incompatible_resource_packs.clear();
                    self.save_options();
                    self.swap_packs(Selection::default());
                }
            }
        }
        let hold = self.swap.ready.is_some();
        (self.streamer.mesh.hold, self.lod.hold, self.sub_levels.hold) = (hold, hold, hold);
        if hold
            && self.streamer.mesh.idle()
            && self.lod.idle()
            && self.sub_levels.idle()
            && let Some(l) = self.swap.ready.take()
        {
            self.put_on(l);
        }
    }

    /// 全部换上。
    fn put_on(&mut self, mut l: Looks) {
        let t = Instant::now();
        let Some(r) = self.renderer.as_mut() else { return };
        self.packs.suspend(r);
        if let Some((herd, models)) = l.mobs.take() {
            match r.set_mobs(models) {
                Ok(()) => self.herd = Some(herd),
                Err(e) => eprintln!("新的动物贴图传不上显卡，照旧：{e}"),
            }
        }
        packs::set_active((*self.swap.chosen).clone());
        let (terrain, animations) = l.install(false);
        self.animations = animations;
        let terrain = match r.set_assets(terrain) {
            Ok(t) => t,
            Err(e) => {
                self.error = Some(format!("新的方块贴图传不上显卡：{e}"));
                return;
            }
        };
        if let Some((w, h, px)) = CROSSHAIR.get().map(|c| (c.width, c.height, c.pixels.clone()))
            && let Ok(Err(e)) = r.post(move |p| p.set_overlay(w, h, &px))
        {
            eprintln!("界面叠加层编译失败：{e}");
        }
        r.forget_effects();
        self.streamer.mesh.restart();
        self.lod.restart();
        self.sub_levels.restart();
        self.pending.clear_terrain();
        self.linger.clear();
        self.glass.clear();
        self.fells = Default::default();
        self.fx.world.looks_changed();
        self.tint = crate::tint::ClimateTint::new(self.streamer.terrain());
        if let Some(g) = self.gui.as_mut() {
            g.icons.set_textures(terrain.layers, terrain.big);
            g.reload(&self.options.language);
        }
        self.packs.resume();
        self.swap.done += 1;
        self.swap.took = self.swap.start.map_or(0.0, |s| s.elapsed().as_secs_f32() * 1000.0);
        println!("资源包换好了：一共 {:.0} 毫秒，换上那一帧 {:.0} 毫秒", self.swap.took, t.elapsed().as_secs_f32() * 1000.0);
    }
}
