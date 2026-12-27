//! 命令试玩（`--ui-test commands:<名字>`，openspec 变更 commands-rules 第 7 组）：按指令键打开聊天栏，把命令逐个字打进去发出去，
//! 和真人输入走同一条路，每隔几刻走一步，边走边核对结果，最后截一张图。
//!
//! - `rules`：`difficulty`、`gamerule`、`tick freeze` 以后牛不动而人能走、`tick unfreeze` 以后世界接着走、
//!   `spawnpoint` 以后 `kill` 自己，不出死亡界面、在设的地方重生、东西还在。
//! - `chat`（openspec 变更 commands-chat 第 6 组）：`help`、`list`、`me`、`msg`、`version`、`datapack list`、`compute`，
//!   反馈都在聊天栏里；再说一句普通的话；最后留着没发出去的 `/datapack disable `，看得到问服务端问来的补全。
//! - `ftb`（openspec 变更 ftb-essentials-mod 第 4 组，要带 `--mods ftbessentials`）：`sethome`、走开、`home`、`back`、
//!   受伤以后 `heal`、`open crafting`、`kit` 建和看；最后留着 `/kit ` 的补全。
//! - `publish`（openspec 变更 open-to-lan 第 2 组）：`publish`、再来一次、`unpublish`、`publish true`；最后留着 `/publish ` 的补全。
//! - `world`（openspec 变更 commands-world 第 3 组）：`clone` 带着箱子里的东西，`forceload`，`spreadplayers` 散开四头牛。
//! - `border`（同上）：`worldborder set` 以后走到墙跟前停住；最后墙在慢慢变大（绿色），屏幕四周发红。
//! - `display`（openspec 变更 commands-display 第 5 组）：两条血条，一头牛和一头猪在定位栏上发信号。
//! - `styles`（openspec 变更 net-text）：带样式的话、折行、队伍的颜色、侧边栏、血条、标题和快捷栏上方的一行。
//! - `dialog`（同 `display`）：对话框里打字、换选项、点按钮，按钮替玩家执行要权限的命令，先问一句；最后停在另一个对话框上。
//! - `posteffect`、`posteffect-<id>`（同上）：`posteffect add @s <id>`，不写是 `invert`；准星和界面不受影响。
//! - `options`、`options-rules`、`options-lock`（openspec 变更 world-options 第 3 组）：暂停菜单点进「世界选项」，打开"允许命令"、
//!   换个人模式和难度，应用；再停在这一页、游戏规则页（改一条、写错一条）、锁难度的弹窗。
//! - `options-lan`（openspec 变更 open-to-lan 第 2 组）：同样进来，打开「局域网」应用，核对真的开放了；再进来停在「多人游戏」一段。
//!
//! 配 `--out` 时截完退出，有一步不对退出码就是 1。

use crate::App;
use crate::options::Act;
use glam::{DVec3, IVec3};
use sim::player::GameMode;

/// 两步之间等几刻。
const WAIT: u64 = 10;
/// `spawnpoint` 设在哪一格。
const BED: IVec3 = IVec3::new(6, 64, 6);

/// 命令试玩的进度。
pub(crate) struct Play {
    what: What,
    step: u32,
    /// 上次走的是第几刻、下一步在第几刻走。
    last: u64,
    next: u64,
    shot: bool,
    pub(crate) errors: u32,
    /// 冻结时记下的：游戏刻、一天里的时刻、牛在哪、人在哪。
    froze: Option<(u64, f64, Vec<DVec3>, DVec3)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum What {
    Rules,
    Chat,
    Ftb,
    Publish,
    World,
    Border,
    Display,
    Styles,
    Dialog,
    PostEffect(&'static str),
    Options,
    OptionsRules,
    OptionsLock,
    OptionsLan,
    /// 名字不认得：第一步就截图（退出码 1）。
    Bad,
}

impl What {
    /// 在菜单里做的：菜单开着不走刻，按帧走。
    fn in_menu(self) -> bool {
        matches!(self, What::Options | What::OptionsRules | What::OptionsLock | What::OptionsLan | What::Dialog)
    }
}

impl Play {
    fn check(&mut self, ok: bool, what: &str) {
        println!("命令试玩 {}：{what}", if ok { "对" } else { "不对" });
        self.errors += !ok as u32;
    }
}

impl App {
    /// 开始命令试玩（见模块说明）。
    pub(crate) fn command_play_start(&mut self, name: &str) {
        let what = match name {
            "rules" => What::Rules,
            "chat" => What::Chat,
            "ftb" => What::Ftb,
            "world" => What::World,
            "border" => What::Border,
            "display" => What::Display,
            "styles" => What::Styles,
            "dialog" => What::Dialog,
            "posteffect" | "posteffect-invert" => What::PostEffect("invert"),
            "posteffect-creeper" => What::PostEffect("creeper"),
            "posteffect-spider" => What::PostEffect("spider"),
            "posteffect-blur" => What::PostEffect("blur"),
            "options" => What::Options,
            "options-rules" => What::OptionsRules,
            "options-lock" => What::OptionsLock,
            "options-lan" => What::OptionsLan,
            "publish" => What::Publish,
            _ => {
                eprintln!("命令试玩：不认得 {name}（只有 rules、chat、ftb、publish、world、border、display、styles、dialog、posteffect[-<id>]、options、options-rules、options-lock、options-lan）");
                What::Bad
            }
        };
        let c = &mut self.camera;
        c.game.player.set_mode(GameMode::Survival);
        c.game.player.flying = false;
        c.game.inv.items = [None; 36];
        c.game.inv.items[0] = sim::item::Stack::named("diamond", 5);
        c.game.inv.selected = 0;
        c.game.drops.list.clear();
        c.game.place(DVec3::new(0.5, 64.0, 0.5), 0.0, 12.0);
        self.cmd_play = Some(Play { what, step: 0, last: u64::MAX, next: 0, shot: false, errors: (what == What::Bad) as u32, froze: None });
    }

    /// 命令试玩每刻走一步。
    pub(crate) fn command_play(&mut self) {
        let Some(mut p) = self.cmd_play.take_if(|p| !p.what.in_menu()) else { return };
        let t = self.camera.game.ticks;
        if t != p.last {
            p.last = t;
            if t >= p.next {
                p.next = t + WAIT;
                match p.what {
                    What::Rules => self.play_rules(&mut p),
                    What::Chat => self.play_chat(&mut p),
                    What::Ftb => self.play_ftb(&mut p),
                    What::Publish => self.play_publish(&mut p),
                    What::World => self.play_world(&mut p),
                    What::Border => self.play_border(&mut p),
                    What::Display => self.play_display(&mut p),
                    What::Styles => self.play_styles(&mut p),
                    What::PostEffect(id) => self.play_post_effect(&mut p, id),
                    What::Bad => self.command_play_finish(&mut p),
                    // 在 `command_play_options` 里走
                    What::Options | What::OptionsRules | What::OptionsLock | What::OptionsLan | What::Dialog => {}
                }
                p.step = p.step.saturating_add(1);
            }
        }
        self.cmd_play = Some(p);
    }

    fn cows(&self) -> Vec<DVec3> {
        self.camera.game.mobs.list.iter().filter(|m| m.kind == sim::mob::Kind::Cow).map(|m| m.pos).collect()
    }

    fn play_rules(&mut self, p: &mut Play) {
        use sim::gamerules::{Difficulty, Rule};
        match p.step {
            0 => {
                for x in [-2.5, 0.5, 3.5] {
                    self.camera.game.mobs.spawn(sim::mob::Kind::Cow, DVec3::new(x, 64.0, 9.5), false, false);
                }
                self.type_command("difficulty hard", true);
            }
            1 => {
                p.check(self.camera.game.lv.difficulty == Difficulty::Hard, "difficulty hard 以后难度是困难");
                self.type_command("gamerule keep_inventory true", true);
            }
            2 => {
                p.check(self.camera.game.lv.game_rules.on(Rule::KEEP_INVENTORY), "gamerule keep_inventory true 以后规则是 true");
                self.type_command("gamerule immediate_respawn true", true);
            }
            3 => self.type_command("tick freeze", true),
            4 => {
                let g = &self.camera.game;
                p.froze = Some((g.lv.time, g.time.now(), self.cows(), g.player.pos));
                self.camera.act(Act::Forward, true);
            }
            5 | 6 => {}
            7 => {
                self.camera.act(Act::Forward, false);
                let g = &self.camera.game;
                if let Some((time, day, cows, at)) = p.froze.take() {
                    let went = g.player.pos.distance(at);
                    p.check(g.lv.time == time && g.time.now() == day, "冻结时游戏刻和时刻没走");
                    p.check(cows.len() == 3 && self.cows() == cows, "冻结时三头牛没动");
                    p.check(went > 2.0, &format!("冻结时人照样能走（走了 {went:.2} 格）"));
                    p.froze = Some((time, day, cows, at));
                }
                self.type_command("tick unfreeze", true);
            }
            8 | 9 => {}
            10 => {
                let time = p.froze.as_ref().map_or(0, |f| f.0);
                p.check(self.camera.game.lv.time > time, "解冻以后世界接着走");
                self.type_command(&format!("spawnpoint @s {} {} {} 180 0", BED.x, BED.y, BED.z), true);
            }
            11 => self.type_command("kill", true),
            12 | 13 => {}
            14 => {
                let g = &self.camera.game;
                let at = g.player.pos;
                p.check(g.player.alive() && self.gui.as_ref().is_some_and(|g| g.death.is_none()), "死了直接重生，没有死亡界面");
                p.check(at.floor().as_ivec3() == BED, &format!("重生在 spawnpoint 设的那一格（现在在 {at:.2}）"));
                let n = g.inv.items[0].map_or(0, |s| s.count);
                p.check(n == 5 && g.drops.list.is_empty(), &format!("死了东西还在（{n} 个钻石，地上 {} 个掉落物）", g.drops.list.len()));
                self.type_command("gamerule random_tick_speed", true);
            }
            15 => self.command_play_finish(p),
            _ => {}
        }
    }

    /// 聊天栏最近的 `n` 行，旧的在前。
    fn said(&self, n: usize) -> Vec<String> {
        let mut v: Vec<String> = self.gui.iter().flat_map(|g| g.chat.said().take(n)).map(str::to_string).collect();
        v.reverse();
        v
    }

    /// 一步发一条，下一步核对它说的话（只核对和语言无关的部分）。
    fn play_chat(&mut self, p: &mut Play) {
        let me = self.camera.game.cmd.me.clone();
        let me = me.name.as_str();
        match p.step {
            0 => self.type_command("help", true),
            1 => {
                let l = self.said(100);
                let has = |s: &str| l.iter().any(|l| l.starts_with(s));
                // 开局手里有钻石，同时会说一句自己取得了进度
                p.check(l.len() > 40 && l.iter().filter(|l| !l.starts_with('/')).all(|l| l.starts_with(me) && l.contains('[')),&format!("help 一行一条（{} 行）", l.len()));
                p.check(has("/time ") && !has("/heal"), "help 里有原版的 time，没有 FTB 的 heal");
                self.type_command("version", true);
            }
            2 => {
                p.check(self.said(12).iter().any(|l| l.contains("26.3")), "version 里有 26.3");
                self.type_command("list uuids", true);
            }
            3 => {
                p.check(self.said(1).iter().any(|l| l.contains(me)), "list uuids 里有自己");
                self.type_command("me 跳了一下", true);
            }
            4 => {
                p.check(self.said(1).iter().any(|l| l.contains(me) && l.contains("跳了一下")), "me 有名字和动作");
                self.type_command("msg @s 你好", true);
            }
            5 => {
                p.check(self.said(2).iter().filter(|l| l.contains("你好")).count() == 2, "msg 给自己：发的一行、收的一行");
                self.type_command("compute default float {type:\"minecraft:constant\",value:2.5} 10", true);
            }
            6 => {
                p.check(self.said(1).iter().any(|l| l.contains("2.5") && l.contains("25")), "compute 算出 2.5，乘 10 是 25");
                self.type_command("datapack list", true);
            }
            7 => {
                p.check(self.said(2).iter().any(|l| l.contains("vanilla")), "datapack list 里有 vanilla");
                self.type_command("datapack ", false);
            }
            8 => {
                let h = crate::commands::hints("datapack", &self.camera);
                p.check(["create", "disable", "enable", "list"].iter().all(|w| h.iter().any(|h| h == w)), &format!("datapack 的补全是 {h:?}"));
                self.type_chat("大家好");
            }
            9 => {
                let want = format!("<{me}> 大家好");
                p.check(self.said(1) == [want.as_str()], &format!("普通的话是 {want}"));
                self.type_command("datapack disable ", false);
            }
            // 要问服务端的候选，隔了几刻，回答已经在输入框上面
            10 => {
                let h = crate::commands::hints("datapack disable", &self.camera);
                p.check(h.iter().any(|h| h == "vanilla"), &format!("datapack disable 的补全是 {h:?}"));
                self.said(20).iter().for_each(|l| println!("  {l}"));
                self.command_play_finish(p);
            }
            _ => {}
        }
    }

    /// 对局域网开放着的端口。
    fn lan_port(&self) -> Option<u16> {
        self.camera.game.lan.host.as_ref().and_then(|h| h.port())
    }

    fn play_publish(&mut self, p: &mut Play) {
        let port = self.lan_port();
        let says = |s: &Self, n: usize| port.is_some_and(|port| s.said(n).iter().any(|l| l.contains(&port.to_string())));
        match p.step {
            0 => self.type_command("publish", true),
            1 => {
                // 进来时给的钻石会达成进度，提示可能插在后面
                p.check(says(self, 2), &format!("publish 以后开放了，聊天栏里有端口（{port:?}）"));
                p.check(!self.camera.game.lan.guest_commands, "不写 allowCommands，来客没有命令权限");
                self.type_command("publish", true);
            }
            2 => {
                p.check(says(self, 1), "再 publish 一次说已经开放了，端口没变");
                self.type_command("unpublish", true);
            }
            3 => {
                p.check(port.is_none(), "unpublish 以后关了");
                self.type_command("publish true", true);
            }
            4 => {
                p.check(says(self, 1) && self.camera.game.lan.guest_commands, "publish true 以后来客有命令权限");
                self.type_command("publish ", false);
            }
            5 => {
                self.said(20).iter().for_each(|l| println!("  {l}"));
                self.command_play_finish(p);
            }
            _ => {}
        }
    }

    /// 模组「FTB Essentials」的指令，要带 `--mods ftbessentials`。
    fn play_ftb(&mut self, p: &mut Play) {
        let (home, away) = (DVec3::new(0.5, 64.0, 0.5), DVec3::new(20.5, 64.0, 20.5));
        let at = self.camera.game.player.pos;
        match p.step {
            0 => {
                let h = crate::commands::hints("", &self.camera);
                p.check(["home", "heal", "kit"].iter().all(|w| h.iter().any(|h| h == w)), "补全里有 home、heal、kit（没有就是没带 --mods ftbessentials）");
                self.type_command("sethome", true);
            }
            1 => self.type_command("tp @s 20.5 64 20.5", true),
            2 => {
                p.check(at.distance(away) < 1.0, &format!("tp 走开了（现在在 {at:.2}）"));
                self.type_command("home", true);
            }
            3 => {
                p.check(at.distance(home) < 1.0, &format!("home 回到设家的地方（现在在 {at:.2}）"));
                self.type_command("back", true);
            }
            4 => {
                p.check(at.distance(away) < 1.0, &format!("back 回到传送之前的地方（现在在 {at:.2}）"));
                self.camera.game.player.hurt(sim::vitals::Cause::Magic, 8.0);
                p.check(self.camera.game.player.vitals.health == 12.0, "受伤以后剩 12 点血");
                self.type_command("heal", true);
            }
            5 => {
                p.check(self.camera.game.player.vitals.health == 20.0, "heal 把血回满");
                self.type_command("open crafting", true);
            }
            6 => {
                p.check(self.gui.as_ref().is_some_and(|g| g.screen.is_some()), "open crafting 打开了界面");
                self.close_screen();
                self.type_command("kit create_from_player_inv starter 10m", true);
            }
            7 => {
                p.check(self.said(1).iter().any(|l| l.contains("starter")), "套件建好了");
                self.type_command("kit show starter", true);
            }
            8 => self.type_command("home", true),
            9 => {
                p.check(at.distance(away) < 1.0, "冷却没过，home 不传送");
                self.said(20).iter().for_each(|l| println!("  {l}"));
                self.type_command("kit ", false);
            }
            10 => self.command_play_finish(p),
            _ => {}
        }
    }

    fn block_name(&self, p: IVec3) -> &'static str {
        let id = sim::Blocks::block(&crate::WorldView(&self.streamer), p.x, p.y, p.z);
        world::blocks::reg().block(id).name
    }

    fn play_world(&mut self, p: &mut Play) {
        let chest = IVec3::new(4, 65, 9);
        let copy = chest - IVec3::X * 8;
        let diamonds = |app: &Self, at: IVec3| app.camera.game.lv.entities.get(&at).and_then(|e| e.items.first().copied().flatten()).map_or(0, |s| s.count);
        match p.step {
            0 => self.type_command("fill 3 64 8 5 64 10 stone_bricks", true),
            1 => self.type_command("setblock 4 65 9 chest{Items:[{Slot:0b,id:\"minecraft:diamond\",count:3}]}", true),
            2 => self.type_command("setblock 3 65 9 torch", true),
            3 => {
                p.check(diamonds(self, chest) == 3, "箱子里有 3 个钻石");
                self.type_command("clone 3 64 8 5 65 10 -5 64 8", true);
            }
            4 => {
                p.check(self.said(1).iter().any(|l| l.contains("18")), "clone 说复制了 18 格");
                p.check(self.block_name(copy) == "chest" && diamonds(self, copy) == 3, "箱子连里面的 3 个钻石一起过来了");
                p.check(self.block_name(copy - IVec3::X) == "torch" && self.camera.game.drops.list.is_empty(), "火把也过来了，没有东西掉下来");
                self.type_command("forceload add 1000 1000", true);
            }
            5 => {
                p.check(self.camera.game.lv.forceloads.contains(&(62, 62)), "forceload 记下了区块 62, 62");
                for x in 0..4 {
                    self.camera.game.mobs.spawn(sim::mob::Kind::Cow, DVec3::new(x as f64 + 0.5, 64.0, 0.5), false, false);
                }
                self.type_command("spreadplayers 0 20 4 8 false @e[type=cow]", true);
            }
            6 => {
                let cows = self.cows();
                let near = cows.iter().all(|c| c.x.abs() < 10.0 && (c.z - 20.0).abs() < 10.0);
                let apart = cows.iter().enumerate().all(|(i, a)| cows[..i].iter().all(|b| a.distance(*b) > 2.0));
                p.check(cows.len() == 4 && near && apart, &format!("四头牛散开在 0、20 附近：{cows:.1?}"));
                self.type_command("forceload query", true);
            }
            // 等远处那一列生成好
            7..=9 => {}
            10 => {
                p.check(self.streamer.column_loaded(1000, 1000), "远处的区块加载着");
                self.command_play_finish(p);
            }
            _ => {}
        }
    }

    fn play_border(&mut self, p: &mut Play) {
        let g = &self.camera.game;
        match p.step {
            0 => self.type_command("worldborder set 20", true),
            1 => {
                p.check(g.lv.border.size() == 20.0, "边界是 20 格宽");
                self.type_command("worldborder warning distance 8", true);
            }
            2 => drop(self.camera.act(Act::Forward, true)),
            // 走到墙跟前，再顶一会儿
            3..=8 => {}
            9 => {
                self.camera.act(Act::Forward, false);
                let z = self.camera.game.player.pos.z;
                p.check((9.6..=9.71).contains(&z), &format!("往南走，停在边界上（z = {z:.3}）"));
                // 斜着看，两面墙都在画面里
                let at = DVec3::new(6.5, 64.0, 6.5);
                self.camera.game.place(at, -35.0, 5.0);
                self.type_command("worldborder set 30 60s", true);
            }
            10 => {
                p.check(g.lv.border.status() == sim::border::Status::Growing && g.lv.border.size() > 20.0, "边界在慢慢变大");
                self.type_command("worldborder get", true);
            }
            11 => self.command_play_finish(p),
            _ => {}
        }
    }

    fn play_display(&mut self, p: &mut Play) {
        let signal = |kind: &str, at: &str| format!("summon {kind} {at} {{NoAI:1b,attributes:[{{id:\"waypoint_transmit_range\",base:1000}}]}}");
        let engine = &self.camera.game.cmd.engine;
        match p.step {
            0 => self.type_command("bossbar add rmc:a {text:\"末影龙\",color:light_purple}", true),
            1 => self.type_command("bossbar set rmc:a players @s", true),
            2 => {
                p.check(engine.boss_bars().count() == 1, "玩家看得见一条血条");
                self.type_command("bossbar set rmc:a value 60", true);
            }
            3 => self.type_command("bossbar set rmc:a color purple", true),
            4 => self.type_command("bossbar add rmc:b \"第二条\"", true),
            5 => self.type_command("bossbar set rmc:b players @s", true),
            6 => self.type_command("bossbar set rmc:b style notched_10", true),
            7 => self.type_command("bossbar set rmc:b value 35", true),
            8 => {
                p.check(engine.boss_bars().map(|b| b.value).collect::<Vec<_>>() == [60, 35], "两条血条的值是 60、35");
                self.type_command(&signal("cow", "4 64 12"), true);
            }
            9 => self.type_command(&signal("pig", "-3 64 12"), true),
            10 => self.type_command("waypoint modify @e[type=cow,limit=1] color red", true),
            11 => {
                let g = &self.camera.game;
                let n = engine.waypoints(&g.lv, &g.player, &g.mobs, g.ride).len();
                p.check(n == 2, &format!("定位栏上有 {n} 个点"));
                self.type_command("waypoint list", true);
            }
            12 => self.command_play_finish(p),
            _ => {}
        }
    }

    fn play_styles(&mut self, p: &mut Play) {
        const LINES: &[&str] = &[
            "scoreboard objectives add a dummy {text:\"得分\",color:gold,bold:true}",
            "scoreboard objectives setdisplay sidebar a",
            "team add r",
            "team modify r color red",
            "team modify r prefix \"[红] \"",
            "team join r @s",
            "scoreboard players set @s a 7",
            "bossbar add rmc:a [{text:\"末影\",color:light_purple,italic:true},{text:\"龙\",color:aqua,bold:true}]",
            "bossbar set rmc:a players @s",
            "msg @s 悄悄话是灰的斜体",
            "give @s stick 3",
            "tellraw @s [\"\",{text:\"红的粗体\",color:red,bold:true},\" 普通 \",{text:\"蓝的斜体\",color:blue,italic:true},\" \",{text:\"下划线\",underlined:true},\" \",{text:\"删除线\",strikethrough:true}]",
            "tellraw @s {translate:\"commands.give.success.single\",color:gray,with:[\"3\",{translate:\"item.minecraft.diamond\",color:aqua},{selector:\"@s\"}]}",
            "tellraw @s [\"\",{text:\"这一段是绿的，长到聊天栏一行放不下，折到第二行以后还应当是绿的粗体，不能变回白色\",color:green,bold:true},\"，到这里才是白的\"]",
            "say 名字在红队里",
            "title @s times 0 200 0",
            "title @s actionbar [\"\",{text:\"快捷栏\",color:yellow},{text:\"上方\",italic:true}]",
            "title @s title {text:\"标题\",color:gold,bold:true,italic:true}",
        ];
        match LINES.get(p.step as usize) {
            Some(l) => self.type_command(l, true),
            None => {
                let l = self.said(5);
                p.check(l.iter().any(|l| l.contains("§l")) && l.iter().any(|l| l.contains("[红]")), &format!("聊天栏里有样式：{l:?}"));
                self.command_play_finish(p);
            }
        }
    }

    fn play_post_effect(&mut self, p: &mut Play, id: &str) {
        match p.step {
            0 => self.type_command(&format!("posteffect add @s {id}"), true),
            1 => {
                let full = format!("minecraft:{id}");
                p.check(self.camera.game.cmd.engine.post_effects() == [full], "玩家身上有这个效果");
                self.type_command("posteffect list @s", true);
            }
            2 => {}
            3 => self.command_play_finish(p),
            _ => {}
        }
    }

    /// 做完：打印聊天栏里说过的话、截图（只截一次）。
    fn command_play_finish(&mut self, p: &mut Play) {
        if p.shot {
            return;
        }
        p.shot = true;
        println!("命令试玩 {:?} 做完，出错 {} 处", p.what, p.errors);
        self.renderer.as_mut().unwrap().want_shot();
    }
}

/// 一步之间等几帧。菜单开着时世界不走刻，按帧数。
const FRAMES: u64 = 15;

impl App {
    /// 世界选项的试玩（openspec 变更 world-options 第 3 组）：每帧调，点击、打字都造成窗口事件。
    pub(crate) fn command_play_options(&mut self, el: &winit::event_loop::ActiveEventLoop) {
        let Some(mut p) = self.cmd_play.take_if(|p| p.what.in_menu()) else { return };
        if self.renderer.is_some() && self.load_done.is_some() && !p.shot {
            p.next += 1;
            if p.next.is_multiple_of(FRAMES) {
                let done = if p.what == What::Dialog { self.play_dialog(el, &mut p) } else { self.play_options(el, &mut p) };
                if let Err(e) = done {
                    p.check(false, &format!("第 {} 步：{e}", p.step));
                    self.command_play_finish(&mut p);
                }
                p.step += 1;
            }
        }
        self.cmd_play = Some(p);
    }

    fn play_dialog(&mut self, el: &winit::event_loop::ActiveEventLoop, p: &mut Play) -> Result<(), String> {
        use crate::gui::menu::{Do, Field, Page, dialog::Answer};
        use sim::gamerules::Difficulty;
        use winit::application::ApplicationHandler;
        match p.step {
            0 => self.type_command(
                r#"dialog show @s {type:multi_action,title:"试玩",inputs:[{type:text,key:a,label:"名字"},{type:single_option,key:d,label:"难度",options:[easy,hard]}],actions:[{label:"换难度",action:{type:"dynamic/run_command",template:"difficulty $(d)"}}]}"#,
                true,
            ),
            1 => {
                self.expect(Page::Dialog.id())?;
                self.click_do(el, Do::Field(Field::Dialog(0)))?;
            }
            2 => {
                self.window_event(el, winit::window::WindowId::dummy(), winit::event::WindowEvent::Ime(winit::event::Ime::Commit("小明".into())));
                self.click_do(el, Do::DialogInput(1))?;
            }
            3 => self.click_do(el, Do::Dialog(0))?,
            4 => {
                self.expect(Page::DialogAsk.id())?;
                p.check(self.camera.game.lv.difficulty == Difficulty::Normal, "还没点是，难度没变");
                self.click_do(el, Do::Answer(Answer::Yes))?;
            }
            5 => {
                p.check(self.camera.game.lv.difficulty == Difficulty::Hard, "点了是，按选的 hard 换了难度");
                p.check(self.menu.is_none(), "对话框关了，回到游戏");
                self.type_command(
                    r#"dialog show @s {type:notice,title:{text:"对话框",color:gold},body:[{type:plain_message,contents:{text:"正文",color:aqua}},{type:item,item:{id:diamond,count:3}}],inputs:[{type:boolean,key:b,label:"开关"},{type:number_range,key:n,label:"数量",start:0,end:10}]}"#,
                    true,
                );
            }
            6 => {
                self.expect(Page::Dialog.id())?;
                self.click_do(el, Do::DialogInput(0))?;
            }
            7 => self.command_play_finish(p),
            _ => {}
        }
        Ok(())
    }

    fn play_options(&mut self, el: &winit::event_loop::ActiveEventLoop, p: &mut Play) -> Result<(), String> {
        use crate::gui::menu::world_opts::WorldOpt::*;
        use crate::gui::menu::{Do, Field, Page};
        use sim::gamerules::{Difficulty, Rule};
        use winit::application::ApplicationHandler;
        let g = &self.camera.game;
        match (p.what, p.step) {
            (_, 0) => {
                let g = &mut self.camera.game;
                g.allow_commands = false;
                g.lv.default_mode = GameMode::Survival;
                g.player.set_mode(GameMode::Survival);
                self.pause();
            }
            (_, 1) => self.click_do(el, Do::Open(Page::World))?,
            (_, 2) => self.click_do(el, Do::WorldOpt(AllowCommands))?,
            (_, 3) => self.click_do(el, Do::WorldOpt(PersonalMode))?,
            (_, 4) => self.click_do(el, Do::WorldOpt(Difficulty))?,
            (_, 5) => {
                p.check(!g.allow_commands && g.player.mode == GameMode::Survival && g.lv.difficulty == Difficulty::Normal, "没点应用以前世界没变");
                self.click_do(el, Do::WorldApply)?;
            }
            (_, 6) => {
                p.check(g.allow_commands, "应用以后允许命令");
                p.check(g.player.mode == GameMode::Creative && g.lv.default_mode == GameMode::Survival, "应用以后玩家是创造，默认模式还是生存");
                p.check(g.lv.difficulty == Difficulty::Hard, "应用以后难度是困难");
                self.expect(Page::Pause.id())?;
                self.click_do(el, Do::Open(Page::World))?;
            }
            (What::OptionsLock, 7) => self.click_do(el, Do::WorldOpt(Lock))?,
            (What::OptionsLock, 8) => self.click_do(el, Do::WorldApply)?,
            (What::OptionsLock, 9) => {
                p.check(!g.lv.difficulty_locked, "弹窗里还没点是，没有锁");
                self.expect(Page::LockDifficulty.id())?;
                self.command_play_finish(p);
            }
            (What::OptionsLan, 7) => self.click_do(el, Do::WorldOpt(Lan))?,
            (What::OptionsLan, 8) => {
                p.check(self.lan_port().is_none(), "没点应用以前没有开放");
                self.click_do(el, Do::WorldApply)?;
            }
            (What::OptionsLan, 9) => {
                p.check(self.lan_port().is_some(), "应用以后开放了");
                self.click_do(el, Do::Open(Page::World))?;
            }
            // 换来客权限，看得到两项一起变；滚到这一段
            (What::OptionsLan, 10) => self.click_do(el, Do::WorldOpt(GuestCommands))?,
            (What::OptionsRules, 7) => self.click_do(el, Do::Open(Page::GameRules))?,
            // 搜索框一打开就能打字
            (What::OptionsRules, 8) => self.window_event(el, winit::window::WindowId::dummy(), winit::event::WindowEvent::Ime(winit::event::Ime::Commit("KEEP_INV".into()))),
            (What::OptionsRules, 9) => self.click_do(el, Do::Rule(Rule::KEEP_INVENTORY))?,
            (What::OptionsRules, 10) => self.click_do(el, Do::RulesDone)?,
            (What::OptionsRules, 11) => {
                p.check(g.lv.game_rules.on(Rule::KEEP_INVENTORY), "点完成以后 keep_inventory 是开");
                self.expect(Page::World.id())?;
                self.click_do(el, Do::Open(Page::GameRules))?;
            }
            // 搜出几条整数的，写一个错的数，留着红字
            (What::OptionsRules, 12) => self.window_event(el, winit::window::WindowId::dummy(), winit::event::WindowEvent::Ime(winit::event::Ime::Commit("max_".into()))),
            (What::OptionsRules, 13) => self.click_do(el, Do::Field(Field::Rule(Rule::MAX_BLOCK_MODIFICATIONS)))?,
            (What::OptionsRules, 14) => self.window_event(el, winit::window::WindowId::dummy(), winit::event::WindowEvent::Ime(winit::event::Ime::Commit("x".into()))),
            (What::Options, 7) => self.click_do(el, Do::WorldOpt(Difficulty))?,
            _ => self.command_play_finish(p),
        }
        Ok(())
    }
}
