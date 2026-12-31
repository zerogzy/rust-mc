//! 吃东西试玩（`--mods ls_spooky_foods --ui-test item-be-play:eat`，openspec 变更 mod-item-blockentity 任务 3.4，照 `windows-play` 的做法）：
//! 生存模式、饥饿值 6，手里拿着 `ls_spooky_foods:ashen_apple`，走玩家真实的输入（按住使用键 `Act::Use`）吃掉一个，
//! 松开；等 40 刻后打印饥饿值、饱和、身上的效果，截一张图（看饥饿条涨了、右上角有抗火的效果图标）。
//! 配 `--out` 时截完退出；出过错（没有物品、200 刻没吃完、吃完没有抗火）退出码是 1。

use crate::App;
use crate::options::Act;
use sim::player::GameMode;

/// 试玩的进度。
pub struct EatPlay {
    /// 按下使用键的那一刻。
    since: Option<u64>,
    /// 吃完（手里数量变了）的那一刻。
    done: Option<u64>,
    /// 开始吃之前手里的数量。
    before: u8,
    shot: bool,
    pub errors: u32,
}

const FOOD: &str = "ls_spooky_foods:ashen_apple";

impl App {
    pub(crate) fn eat_play_start(&mut self) {
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Survival);
        c.game.player.flying = false;
        // 抬头看天：右键打不到方块，只会吃
        c.game.player.x_rot = -60.0;
        c.game.player.vitals.food = 6;
        c.game.player.vitals.saturation = 0.0;
        c.game.player.vitals.effects.clear();
        c.game.inv.items = [const { None }; 36];
        c.game.inv.offhand = None;
        c.game.inv.selected = 0;
        c.game.inv.items[0] = sim::item::Stack::named(FOOD, 4);
        let mut errors = 0;
        if c.game.inv.items[0].is_none() {
            eprintln!("吃东西试玩：没有物品 {FOOD}（Spooky Foods 没装？）");
            errors += 1;
        }
        self.eat_play = Some(EatPlay { since: None, done: None, before: 4, shot: false, errors });
    }

    /// 每帧调一次；一刻只走一步。
    pub(crate) fn eat_play(&mut self) {
        let Some(mut p) = self.eat_play.take() else { return };
        let t = self.camera.game.ticks;
        let c = &mut self.camera;
        let count = c.game.inv.items[0].clone().map_or(0, |s| s.count);
        match (p.since, p.done) {
            // 等进了世界几刻再按下（第 20 刻）
            (None, _) if t >= 20 => {
                c.act(Act::Use, true);
                p.since = Some(t);
            }
            (Some(since), None) => {
                if count != p.before {
                    c.act(Act::Use, false);
                    p.done = Some(t);
                    println!("吃东西试玩 第 {} 刻吃完（按住 {} 刻）", t, t - since);
                } else if t > since + 200 {
                    c.act(Act::Use, false);
                    eprintln!("吃东西试玩：按住 200 刻没吃完 {FOOD}");
                    p.errors += 1;
                    p.done = Some(t);
                }
            }
            (Some(_), Some(done)) if t >= done + 40 && !p.shot => {
                p.shot = true;
                let v = &c.game.player.vitals;
                println!("吃东西试玩 饥饿值 {}，饱和 {:.1}，手里 {}", v.food, v.saturation, c.game.inv.items[0].clone().map_or("空".to_string(), |s| format!("{} ×{}", s.name(), s.count)));
                for (e, ticks, amp) in &v.effects {
                    println!("吃东西试玩 效果 {e:?} 剩 {ticks} 刻 amplifier {amp}");
                }
                if !v.has(sim::vitals::Effect::FireResistance) {
                    eprintln!("吃东西试玩：吃完身上没有抗火");
                    p.errors += 1;
                }
                println!("吃东西试玩 出错 {} 处", p.errors);
                self.renderer.as_mut().unwrap().want_shot();
            }
            _ => {}
        }
        self.eat_play = Some(p);
    }
}
