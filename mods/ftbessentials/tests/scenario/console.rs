//! 场景测试：控制台执行模组指令、对选到的玩家做（openspec 变更 console-mod-commands，`specs/mod-commands/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。控制台走 `Game::execute_console`，玩家走 `Game::run_line`。
//! 事件总线里除了 ftbessentials 还有 carryon：「只能由玩家做的指令」要用它的 `carryon clear`。

use super::essentials::{FEET, Flat, st, tr};
use game::{Game, Out, Someone};
use glam::{DVec3, IVec3};
use sim::commands::{Ban, Me, NameAndId, Outcome, ServerHost};
use sim::hooks::{BlockSnapshot, Hooks};
use sim::hooks::command::{Feedback, PermissionLevel, Text};
use sim::mob::PLAYER;
use sim::player::{GameMode, Player};
use std::sync::{Arc, OnceLock};

// ---------------- 控制台 ----------------

/// 控制台那一侧的服务器。模组指令用不到名单和连接，一碰就失败。
struct Untouched;

fn no() -> ! {
    panic!("模组指令不应碰服务器的名单和连接")
}

impl ServerHost for Untouched {
    fn find_profile(&mut self, _: &str) -> Option<NameAndId> {
        no()
    }
    fn address(&self, _: u128) -> Option<String> {
        no()
    }
    fn disconnect(&mut self, _: u128, _: Text) {
        no()
    }
    fn transfer(&mut self, _: u128, _: &str, _: i32) {
        no()
    }
    fn tell(&mut self, _: u128, _: Text) {
        no()
    }
    fn log(&mut self, _: Text) {
        no()
    }
    fn bans(&mut self) -> Vec<Ban> {
        no()
    }
    fn is_banned(&mut self, _: &NameAndId) -> bool {
        no()
    }
    fn ban(&mut self, _: &NameAndId, _: &str, _: Option<&str>) {
        no()
    }
    fn pardon(&mut self, _: &NameAndId) {
        no()
    }
    fn ip_bans(&mut self) -> Vec<Ban> {
        no()
    }
    fn is_ip_banned(&mut self, _: &str) -> bool {
        no()
    }
    fn ban_ip(&mut self, _: &str, _: &str, _: Option<&str>) {
        no()
    }
    fn pardon_ip(&mut self, _: &str) {
        no()
    }
    fn is_op(&mut self, _: &NameAndId) -> bool {
        no()
    }
    fn op(&mut self, _: &NameAndId) {
        no()
    }
    fn deop(&mut self, _: &NameAndId) {
        no()
    }
    fn using_white_list(&self) -> bool {
        no()
    }
    fn set_using_white_list(&mut self, _: bool) {
        no()
    }
    fn enforce_white_list(&self) -> bool {
        no()
    }
    fn white_list(&self) -> Vec<String> {
        no()
    }
    fn is_white_listed(&mut self, _: &NameAndId) -> bool {
        no()
    }
    fn white_list_add(&mut self, _: &NameAndId) {
        no()
    }
    fn white_list_remove(&mut self, _: &NameAndId) {
        no()
    }
    fn reload_white_list(&mut self) {
        no()
    }
    fn save_everything(&mut self, _: bool) -> bool {
        no()
    }
    fn set_auto_save(&mut self, _: bool) -> bool {
        no()
    }
    fn set_idle_timeout(&mut self, _: i32) {
        no()
    }
    fn halt(&mut self) {
        no()
    }
    fn console_informs_admins(&self) -> bool {
        no()
    }
}

// ---------------- 几个人 ----------------

/// 装了 ftbessentials 和 carryon 的事件总线，这个文件的测试共用一份。
fn hooks() -> Arc<Hooks> {
    static HOOKS: OnceLock<Arc<Hooks>> = OnceLock::new();
    HOOKS
        .get_or_init(|| {
            modtest::install_test_mods_with(&[&ftbessentials::MOD]);
            let mods = modlist::selected(Some(&["ftbessentials", "carryon"])).expect("模组列表里应有这两个");
            let rules = modtest::RulesDir::new();
            let env = sim::hooks::Env { rules_dir: rules.path().to_path_buf() };
            Arc::new(sim::hooks::build(&mods, &env).unwrap_or_else(|e| panic!("两个模组应通过启动检查：{e}")))
        })
        .clone()
}

/// 一条反馈：成功的，或者失败的。文字用假翻译写成 `键(参数, 参数)`。
#[derive(Debug, PartialEq)]
enum Said {
    Good(String),
    Bad(String),
}

fn good(s: &str) -> Said {
    Said::Good(s.to_string())
}

fn bad(s: &str) -> Said {
    Said::Bad(s.to_string())
}

fn said(feedback: &[Feedback]) -> Vec<Said> {
    let show = |t: &Text| t.clone().named(&tr).render(&tr);
    let one = |f: &Feedback| match f {
        Feedback::Success(t) => Said::Good(show(t)),
        Feedback::Failure(t) => Said::Bad(show(t)),
    };
    feedback.iter().map(one).collect()
}

const NEEDS_PLAYER: &str = "permissions.requires.player";
const NOT_FOUND: &str = "argument.entity.notfound.player";

/// 应报 `key`：没有参数，不是解析错误，反馈只有这一行失败的。
#[track_caller]
fn assert_error(line: &str, o: &Outcome, key: &str) {
    let e = o.error.as_ref().unwrap_or_else(|| panic!("{line} 应报错，实际 {o:?}"));
    assert_eq!((e.key(), e.args().len(), e.cursor()), (Some(key), 0, None), "{line} 报的错");
    assert_eq!(said(&o.feedback), [bad(key)], "{line} 的反馈");
    assert!(o.results.iter().all(|r| !r.0), "{line} 不应有做成的：{:?}", o.results);
}

/// 应没有报错，每个执行者一个返回值。
#[track_caller]
fn assert_ok(line: &str, o: &Outcome, results: &[(bool, i32)]) {
    assert!(o.error.is_none(), "{line} 不应报错：{:?}", o.error);
    assert_eq!(o.results, results, "{line} 的返回值");
}

/// 一个服务器：世界出生点在原点，进来的人都是生存模式。
struct Server {
    g: Game,
    w: Flat,
}

impl Server {
    /// 只有 `name` 一个人，坐 0 号位。
    fn new(name: &str, pos: DVec3) -> Self {
        let hooks = hooks();
        let mut g = Game::new(pos, GameMode::Survival);
        g.lv.set_hooks(hooks.clone());
        g.mobs.set_hooks(hooks);
        g.world_spawn = Some(IVec3::new(0, 64, 0));
        g.spawned = true;
        g.player.flying = false;
        g.inv = Default::default();
        g.set_me(Me::new(name, 1));
        assert_eq!(g.id, PLAYER, "前提：第一个人坐 0 号位");
        Self { g, w: Flat::default() }
    }

    /// 没有人在线。
    fn empty() -> Self {
        let mut s = Self::new("Alice", FEET);
        s.g.leave(PLAYER).expect("Alice 应在场");
        assert_eq!((s.g.crowd(), s.g.ids()), (0, vec![]), "前提：没有人在线");
        s
    }

    /// Alice 和 Bob，相距 3 格，都受了伤：5 点血、7 点血。返回 Bob 的编号。
    fn two_hurt() -> (Self, u32) {
        let mut s = Self::new("Alice", FEET);
        let bob = s.join("Bob", 2, FEET + DVec3::X * 3.0);
        s.on(PLAYER, |g| g.player.vitals.health = 5.0);
        s.on(bob, |g| g.player.vitals.health = 7.0);
        assert_eq!((s.health(PLAYER), s.health(bob)), (5.0, 7.0), "前提：两人都受了伤");
        (s, bob)
    }

    fn join(&mut self, name: &str, uuid: u128, pos: DVec3) -> u32 {
        let mut s = Someone::new(Me::new(name, uuid), GameMode::Survival);
        s.player = Player::new(pos, GameMode::Survival);
        s.player.flying = false;
        s.spawned = true;
        self.g.join(s)
    }

    fn on<R>(&mut self, who: u32, f: impl FnOnce(&mut Game) -> R) -> R {
        self.g.as_player(who, f).unwrap_or_else(|| panic!("{who} 应在场"))
    }

    /// 控制台执行一行，跑完换过的人要换回来。
    fn console(&mut self, line: &str) -> Outcome {
        let before = self.g.ids();
        let o = self.g.execute_console(line, &mut self.w, &mut Untouched);
        assert_eq!(self.g.ids(), before, "{line} 跑完没换回来");
        o
    }

    /// 玩家执行一行，返回给他的反馈，跑完换过的人要换回来。
    fn run(&mut self, who: u32, line: &str) -> Vec<Said> {
        let before = self.g.ids();
        let w = &mut self.w;
        let f = self.g.as_player(who, |g| g.run_line(line, w)).unwrap_or_else(|| panic!("{who} 应在场"));
        assert_eq!(self.g.ids(), before, "{line} 跑完没换回来");
        said(&f)
    }

    fn health(&self, who: u32) -> f32 {
        self.g.body_of(who).unwrap_or_else(|| panic!("{who} 应在场")).vitals.health
    }

    fn food(&self, who: u32) -> i32 {
        self.g.body_of(who).unwrap_or_else(|| panic!("{who} 应在场")).vitals.food
    }

    fn may_fly(&self, who: u32) -> bool {
        self.g.body_of(who).unwrap_or_else(|| panic!("{who} 应在场")).may_fly()
    }

    /// 物品栏里有几个石头。
    fn stones(&mut self, who: u32) -> u32 {
        self.on(who, |g| g.inv.items.iter().flatten().filter(|s| s.name() == "stone").map(|s| u32::from(s.count)).sum())
    }

    /// 这个人的样子，加上世界的、服务器的附件（路径点、套件在服务器上）：(哪一样, 内容)。
    fn state(&mut self, who: u32) -> Vec<(&'static str, String)> {
        self.on(who, |g| {
            let (p, v, inv) = (&g.player, &g.player.vitals, &g.inv);
            vec![
                ("位置和朝向", format!("{:?}", (p.pos, p.y_rot, p.x_rot))),
                ("血量、饱食、饱和、着火", format!("{:?}", (v.health, v.food, v.saturation, v.fire))),
                ("效果", format!("{:?}", v.effects)),
                ("飞行", format!("{:?}", (p.may_fly(), p.flying))),
                ("速度", format!("{:?}", p.speed_modifiers)),
                ("物品", format!("{:?}", (inv.items.clone(), inv.armor.clone(), inv.offhand.clone(), inv.carried.clone()))),
                ("手占着（抱着什么在附件里）", format!("{:?}", inv.hands.busy)),
                ("附件", format!("{:?}", p.attachments.save())),
                ("世界的附件", format!("{:?}", g.lv.attachments.save())),
                ("服务器的附件", format!("{:?}", g.lv.shared.attachments.save())),
                ("界面", format!("{:?}", g.menu.menu)),
                ("提示", format!("{:?}", g.hands_on.note)),
            ]
        })
    }
}

// ---------------- 控制台执行模组指令 ----------------

// mod-commands / 控制台执行模组指令 / 不用玩家的指令
#[test]
fn 不用玩家的指令() {
    let mut s = Server::empty();
    let o = s.console("kit list");
    assert_ok("kit list", &o, &[(true, 1)]);
    assert_eq!(said(&o.feedback), [good("ftbessentials.kit.count(0)")], "一个套件也没有，只有这一行");
}

// mod-commands / 控制台执行模组指令 / 只能由玩家做的指令
#[test]
fn 只能由玩家做的指令() {
    for line in ["heal", "fly", "sethome", "spawn", "hat", "trashcan", "speed 50", "setwarp a", "carryon clear"] {
        // 离出生点 30 格，受了伤，手上石头、头上泥土：每条指令真做了都看得出来
        let mut s = Server::new("Alice", FEET + DVec3::X * 30.0);
        s.on(PLAYER, |g| {
            g.op = Some(PermissionLevel::Owners);
            g.player.vitals.health = 5.0;
            g.inv.items[g.inv.selected] = st("stone");
            g.inv.armor[3] = st("dirt");
            if line == "carryon clear" {
                let state = world::id_of("chest").expect("应有箱子");
                let key = g.lv.hooks.attachment("carryon:carry").expect("应装着 Carry On");
                g.player.attachments.set_data(key, carryon::Carry::Block(BlockSnapshot { state, entity: None }));
                g.inv.hands = g.lv.hooks.hands(&g.player.attachments);
            }
        });
        let before = s.state(PLAYER);

        let o = s.console(line);
        assert_error(line, &o, NEEDS_PLAYER);
        assert_eq!(s.state(PLAYER), before, "控制台执行 {line} 后 Alice 应不变");
        let warps = s.console("listwarps");
        assert_ok("listwarps", &warps, &[(true, 1)]);
        assert_eq!(said(&warps.feedback), [good("ftbessentials.none")], "控制台执行 {line} 后应没有路径点");

        // 对照：Alice 自己执行就会变，证明上面比的东西看得出来
        s.run(PLAYER, line);
        assert_ne!(s.state(PLAYER), before, "对照：Alice 自己执行 {line} 应有变化");
    }
}

// mod-commands / 控制台执行模组指令 / 控制台写错了
#[test]
fn 控制台写错了() {
    let mut s = Server::new("Alice", FEET);
    let o = s.console("kit nosuch");
    let e = o.error.as_ref().expect("应报错");
    assert_eq!((e.key(), e.args().len()), (Some("command.unknown.argument"), 0));
    assert_eq!(e.at, Some(("kit nosuch".to_string(), 4)), "出错的位置是 nosuch 开头");
    assert_eq!(said(&o.feedback), [bad("command.unknown.argument"), bad("kit nosuchcommand.context.here")], "说明一行，出错的位置一行");
    assert!(o.results.iter().all(|r| !r.0), "不应有做成的：{:?}", o.results);
}

// mod-commands / 控制台执行模组指令 / 控制台打开末影箱
#[test]
fn 控制台打开末影箱() {
    let mut s = Server::new("Alice", FEET);
    s.g.op = Some(PermissionLevel::Owners);
    let opened = |s: &Server| s.g.menu.menu.is_some() || s.g.out.iter().any(|o| matches!(o, Out::Open { .. }));
    assert!(!opened(&s), "前提：Alice 没有开着界面");
    for line in ["enderchest", "enderchest Alice"] {
        let o = s.console(line);
        assert_ok(line, &o, &[(true, 0)]);
        assert_eq!(said(&o.feedback), [bad("ftbessentials.enderchest.unable")], "{line}");
        assert!(!opened(&s), "{line}：Alice 不应打开界面");
    }
    s.run(PLAYER, "enderchest");
    assert!(opened(&s), "对照：Alice 自己执行会打开");
}

// ---------------- 对选到的玩家做 ----------------

// mod-commands / 对选到的玩家做 / 玩家治疗别人
#[test]
fn 玩家治疗别人() {
    let (mut s, bob) = Server::two_hurt();
    s.on(PLAYER, |g| g.op = Some(PermissionLevel::Gamemasters));
    s.on(bob, |g| g.op = Some(PermissionLevel::All));
    let alice = s.state(PLAYER);
    assert_eq!(s.run(PLAYER, "heal bob"), [], "没有反馈，也没有报错");
    assert_eq!((s.health(PLAYER), s.health(bob)), (5.0, 20.0), "Alice、Bob 的血");
    assert_eq!(s.state(PLAYER), alice, "Alice 别的也不变");
}

// mod-commands / 对选到的玩家做 / 控制台治疗玩家
#[test]
fn 控制台治疗玩家() {
    let (mut s, bob) = Server::two_hurt();
    let alice = s.state(PLAYER);
    let o = s.console("heal Bob");
    assert_ok("heal Bob", &o, &[(true, 1)]);
    assert_eq!(said(&o.feedback), []);
    assert_eq!((s.health(PLAYER), s.health(bob)), (5.0, 20.0), "Alice、Bob 的血");
    assert_eq!(s.state(PLAYER), alice, "Alice 别的也不变");
}

// mod-commands / 对选到的玩家做 / 给所有人
#[test]
fn 给所有人() {
    let mut s = Server::new("Alice", FEET);
    let bob = s.join("Bob", 2, FEET + DVec3::X * 3.0);
    s.on(PLAYER, |g| {
        g.op = Some(PermissionLevel::Gamemasters);
        g.inv.items[0] = sim::item::Stack::named("stone", 3);
    });
    assert_eq!(s.run(PLAYER, "kit create_from_player_inv a"), [good("ftbessentials.kit.created(a)")], "前提：套件建好了");
    assert_eq!((s.stones(PLAYER), s.stones(bob)), (3, 0), "前提：Alice 留着建套件用的 3 个，Bob 没有");

    let o = s.console("kit give @a a");
    assert_ok("kit give @a a", &o, &[(true, 1), (true, 1)]);
    let line = "ftbessentials.kit.gave_to_players(a, 1)";
    assert_eq!(said(&o.feedback), [good(line), good(line)], "一人一行");
    assert_eq!((s.stones(PLAYER), s.stones(bob)), (6, 3), "两人各多 3 个石头");
}

// mod-commands / 对选到的玩家做 / 控制台的选择器
#[test]
fn 控制台的选择器() {
    // Bob 先进来，坐 0 号位：`@s`、`@p` 要是错当成 0 号位的人就会选到他
    let mut s = Server::new("Bob", FEET + DVec3::X * 40.0);
    let bob = PLAYER;
    let alice = s.join("Alice", 2, FEET + DVec3::X * 2.0);
    for who in [alice, bob] {
        s.on(who, |g| g.player.vitals.food = 4);
        assert_eq!((s.food(who), s.may_fly(who)), (4, false), "前提：饿着，不能飞");
    }

    assert_error("feed @s", &s.console("feed @s"), NOT_FOUND);
    assert_eq!((s.food(alice), s.food(bob)), (4, 4), "谁也没有喂");

    let before = s.state(bob);
    let o = s.console("fly @p");
    assert_ok("fly @p", &o, &[(true, 1)]);
    assert_eq!((s.may_fly(alice), s.may_fly(bob)), (true, false), "只有 Alice 会飞");
    assert_eq!(s.state(bob), before, "Bob 什么也不变");
}

// mod-commands / 对选到的玩家做 / 没有这个人
#[test]
fn 没有这个人() {
    let mut s = Server::new("Alice", FEET);
    s.on(PLAYER, |g| {
        g.op = Some(PermissionLevel::Gamemasters);
        g.player.vitals.health = 5.0;
    });
    let before = s.state(PLAYER);
    assert_eq!(s.run(PLAYER, "heal Nobody"), [bad(NOT_FOUND)]);
    assert_eq!(s.health(PLAYER), 5.0, "Alice 的血不变");
    assert_eq!(s.state(PLAYER), before, "Alice 别的也不变");

    let mut s = Server::empty();
    for line in ["heal @p", "kit give @a a"] {
        assert_error(line, &s.console(line), NOT_FOUND);
    }
}

// mod-commands / 对选到的玩家做 / 权限按发命令的人算
#[test]
fn 权限按发命令的人算() {
    let (mut s, bob) = Server::two_hurt();
    s.on(PLAYER, |g| g.op = Some(PermissionLevel::All));
    s.on(bob, |g| g.op = Some(PermissionLevel::Owners));
    let before = (s.state(PLAYER), s.state(bob));
    assert_eq!(s.run(PLAYER, "heal Bob"), [bad("command.unknown.command"), bad("heal Bobcommand.context.here")]);
    assert_eq!((s.health(PLAYER), s.health(bob)), (5.0, 7.0), "两人的血不变");
    assert_eq!((s.state(PLAYER), s.state(bob)), before, "两人别的也不变");
    // 对照：反过来 Bob 够格，治得了 0 级的 Alice
    assert_eq!(s.run(bob, "heal Alice"), []);
    assert_eq!((s.health(PLAYER), s.health(bob)), (20.0, 7.0), "对照：Bob 治好了 Alice");
}
