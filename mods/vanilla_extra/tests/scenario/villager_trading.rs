//! 场景测试：村民的交易（openspec 变更 vanilla-extra-villager-mob，specs/villager-trading/spec.md），不读官方 jar 的。
//!
//! 和玩家平常一样：右键村民，照客户端那样打开界面，点格子、按按钮都是客户端会发的 [`Action`]。
//! 读 jar 的几个场景在 `villager_trades_jar.rs`。

use crate::vanilla_extra::kind;
use crate::villager::{FIND, Flat, ME, MORNING, Town, WORK_TIME, at, block, st, town, wheat_offer};
use game::interact::Event;
use game::menu::{ContainerInput, SlotRef};
use game::{Action, Game, NoHost, Pointed, Show, Someone};
use glam::DVec3;
use modtest::sim;
use sim::commands::Me;
use sim::hooks::command::PermissionLevel;
use sim::item::{Slot, Stack};
use sim::mob::PLAYER;
use sim::mob::brain_ai::Activity;
use sim::player::{GameMode, Player};
use sim::text::Text;
use sim::trading::{ItemCost, MerchantOffer, MerchantOffers};
use sim::uses::Menu;
use sim::vitals::Effect;
use vanilla_extra::villager::gossip::GossipType;
use vanilla_extra::villager::{Extra, FARMER, NONE};
use vanilla_extra::zombie_villager::PROFESSIONS;
use world::log::Capture;
use world::AIR;

// ---------------- 辅助 ----------------

/// 走一刻，右键点开的界面照客户端那样打开。返回这一刻里村民答应（yes）、摇头（no）的声音。
fn tick(t: &mut Town) -> Vec<&'static str> {
    let Town { g, w, .. } = t;
    let r = g.tick_all(w, &mut [] as &mut [(u32, NoHost)]);
    for (who, p) in &r.people {
        for e in &p.events {
            if let Event::Open(menu) = e {
                g.as_player(*who, |g| g.open_menu(*menu, AIR, w));
            }
        }
    }
    let voice = |s: &Show| match s {
        Show::Sound { sound, .. } if sound == "minecraft:entity.villager.yes" => Some("yes"),
        Show::Sound { sound, .. } if sound == "minecraft:entity.villager.no" => Some("no"),
        _ => None,
    };
    r.shows.iter().filter_map(voice).collect()
}

fn ticks(t: &mut Town, n: u32) -> Vec<&'static str> {
    (0..n).flat_map(|_| tick(t)).collect()
}

/// 一个有这几笔交易的一级农民。有经验的没有工作方块也留着职业。
fn farmer(t: &mut Town, offers: Vec<MerchantOffer>) -> u32 {
    let id = t.villager(at(0, 0));
    t.edit(id, |v| (v.profession, v.xp, v.offers) = (FARMER, 2, Some(MerchantOffers(offers))));
    tick(t);
    id
}

/// 用命令放一只村民。
fn summon(t: &mut Town, nbt: &str) -> u32 {
    let before = t.villagers();
    let out = t.g.execute(&format!("summon minecraft:villager 0.5 64 0.5 {nbt}"), PermissionLevel::Owners, &mut t.w);
    assert!(out.error.is_none(), "前提：summon 报错：{:?}", out.error);
    let new: Vec<_> = t.villagers().into_iter().filter(|id| !before.contains(id)).collect();
    let [id] = new[..] else { panic!("前提：应正好多一只：{new:?}") };
    tick(t);
    id
}

fn is_open(g: &Game, id: u32) -> bool {
    matches!(g.menu.menu, Some(Menu::Entity(m, _)) if m == id)
}

/// 走到跟前右键，打开它的交易界面。
fn open(t: &mut Town, id: u32) {
    t.click(id);
    tick(t);
    assert!(is_open(&t.g, id), "右键应打开交易界面");
}

/// 选第几笔。
fn choose(t: &mut Town, button_id: i32) {
    t.g.act(Action::ContainerButtonClick { container_id: t.g.menu.id, button_id }, &mut t.w);
}

/// 左键点一格。
fn press(t: &mut Town, slot: SlotRef, input: ContainerInput) {
    let slot_num = t.g.menu.slots.iter().position(|s| *s == slot).unwrap_or_else(|| panic!("界面里应有 {slot:?}")) as i16;
    t.g.act(Action::ContainerClick { container_id: t.g.menu.id, slot_num, button_num: 0, input }, &mut t.w);
}

fn close(g: &mut Game, w: &mut Flat) {
    g.act(Action::ContainerClose { container_id: g.menu.id }, w);
    assert!(g.menu.menu.is_none(), "前提：界面关了");
}

/// 开着的界面看到的交易。
fn seen(g: &Game) -> Extra {
    Extra::read(&g.menu.payload).expect("交易界面有多发的数据")
}

/// 开着的界面上第一笔第一种要付几个。
fn price(g: &Game) -> i32 {
    seen(g).offers.0[0].cost_a_count()
}

fn offer(t: &Town, id: u32, k: usize) -> &MerchantOffer {
    &t.v(id).offers.as_ref().expect("有交易").0[k]
}

/// 物品栏 36 格里一共有几个。
fn bag(t: &Town, name: &str) -> u32 {
    t.g.inv.items.iter().flatten().filter(|s| s.name() == name).map(|s| s.count as u32).sum()
}

fn some(name: &str, n: u8) -> Slot {
    Some(st(name, n))
}

/// 1 个绿宝石换 6 个面包。
fn bread_offer() -> MerchantOffer {
    MerchantOffer::new(ItemCost::new(st("emerald", 1)), None, st("bread", 6), 16, 1, 0.05)
}

// ---------------- 一级里掷出哪几笔 ----------------

/// 能力 villager-trading / 需求「一级里掷出哪几笔」 / 场景「物品还没有」
#[test]
fn 物品还没有() {
    let log = Capture::start();
    let mut t = town(Flat::default(), MORNING);
    // 原版有、引擎还没有的两种
    let missing = ["debug_stick", "knowledge_book"];
    for name in missing {
        assert!(Stack::named(name, 1).is_none(), "前提：引擎里没有 {name}");
    }
    let [wants, gives] = missing;
    let trade = |a: &str, b: &str| format!(r#"{{"wants": {{"id": "minecraft:{a}"}}, "gives": {{"id": "minecraft:{b}"}}}}"#);
    t._pack.write("data/minecraft/villager_trade/farmer/1/wants.json", &trade(wants, "emerald"));
    t._pack.write("data/minecraft/villager_trade/farmer/1/gives.json", &trade("emerald", gives));
    t._pack.write(
        "data/minecraft/trade_set/farmer/level_1.json",
        r#"{"trades": ["minecraft:farmer/1/wants", "minecraft:farmer/1/gives", "minecraft:farmer/1/w20"], "amount": 3}"#,
    );
    let out = t.g.execute("reload", PermissionLevel::Owners, &mut t.w);
    assert!(out.error.is_none(), "前提：reload 报错：{:?}", out.error);

    for n in 0..5 {
        let id = t.villager(at(n * 3, 0));
        t.edit(id, |v| (v.profession, v.xp) = (FARMER, 2));
        tick(&mut t);
        let offers = &t.v(id).offers.as_ref().expect("掷过了").0;
        let names: Vec<_> = offers.iter().map(|o| (o.base_cost_a.stack.name(), o.base_cost_a.count(), o.result.name())).collect();
        assert_eq!(names, [("wheat", 20, "emerald")], "只剩物品都有的那一笔，没有换成别的");
    }
    for name in missing {
        let lines = log.lines().into_iter().filter(|l| l.contains(&format!("minecraft:{name}"))).count();
        assert_eq!(lines, 1, "{name} 在日志里写一行");
    }
}

// ---------------- 价钱 ----------------

/// 能力 villager-trading / 需求「价钱」 / 场景「卖光一次涨价」
#[test]
fn 卖光一次涨价() {
    let mut t = town(Flat::default(), MORNING);
    let id = farmer(&mut t, vec![wheat_offer()]);
    // 正好 16 次的：320 个
    t.g.inv.items[9..14].fill(some("wheat", 64));
    open(&mut t, id);
    assert_eq!(price(&t.g), 20, "前提：底价");
    // 一叠换 3 次，剩下的凑成第 16 次
    for _ in 0..6 {
        choose(&mut t, 0);
        press(&mut t, SlotRef::Result, ContainerInput::QuickMove);
    }
    assert_eq!((offer(&t, id, 0).uses, bag(&t, "emerald")), (16, 16), "前提：卖光了");

    // 什么时候补货在「一天两次」里测，这里只看补一次以后的价钱
    let restock = |t: &mut Town| {
        let now = t.g.lv.time as i64;
        t.edit(id, |v| v.restock(now));
        tick(t);
        assert_eq!(offer(t, id, 0).uses, 0, "前提：补了货");
        (offer(t, id, 0).demand, price(&t.g))
    };
    assert_eq!(restock(&mut t), (16, 36), "20 + floor(20 × 16 × 0.05)");
    assert_eq!(restock(&mut t).1, 20, "一次没卖，回到底价");
    assert_eq!(restock(&mut t).1, 20, "不会更低");
}

/// 能力 villager-trading / 需求「价钱」 / 场景「名声」
#[test]
fn 名声() {
    let mut t = town(Flat::default(), MORNING);
    let id = farmer(&mut t, vec![wheat_offer()]);
    let yi = join(&mut t);
    t.edit(id, |v| v.gossips.add(ME, GossipType::Trading, 20));
    assert_eq!(t.v(id).gossips.reputation(ME), 20, "前提：甲的名声");

    open(&mut t, id);
    assert_eq!(price(&t.g), 19, "20 − floor(20 × 0.05)");
    close(&mut t.g, &mut t.w);
    assert_eq!(offer(&t, id, 0).special_price_diff, 0, "关上时清掉");

    click_as(&mut t, yi, id);
    tick(&mut t);
    let theirs = t.g.as_player(yi, |g| (is_open(g, id), price(g)));
    assert_eq!(theirs, Some((true, 20)), "没打过交道的是底价");
}

// ---------------- 买东西 ----------------

/// 乙进来，站在远处。
fn join(t: &mut Town) -> u32 {
    let mut s = Someone::new(Me::new("乙", 2), GameMode::Survival);
    s.player = Player::new(DVec3::new(4.5, 64.0, 24.5), GameMode::Survival);
    (s.player.on_ground, s.spawned) = (true, true);
    let id = t.g.join(s);
    tick(t);
    id
}

/// 这个玩家走到跟前空手右键。
fn click_as(t: &mut Town, who: u32, id: u32) {
    let p = t.mob(id).pos - DVec3::Z * 1.5;
    let Town { g, w, .. } = t;
    g.as_player(who, |g| {
        (g.player.pos, g.player.old_pos) = (p, p);
        g.act(Action::Interact { entity: Pointed::Mob(id), location: DVec3::Y }, w);
    })
    .expect("前提：在场");
}

/// 能力 villager-trading / 需求「买东西」 / 场景「用小麦换绿宝石」
#[test]
fn 用小麦换绿宝石() {
    let mut t = town(Flat::default(), MORNING);
    let id = farmer(&mut t, vec![bread_offer(), wheat_offer()]);
    t.g.inv.items[9] = some("wheat", 30);
    open(&mut t, id);
    choose(&mut t, 1);
    assert_eq!((t.g.inv.craft[0].clone(), bag(&t, "wheat")), (some("wheat", 30), 0), "小麦搬进了要付的格子");
    assert_eq!(t.g.menu.result, some("emerald", 1), "结果格");
    press(&mut t, SlotRef::Result, ContainerInput::Pickup);
    assert_eq!((t.g.inv.carried.clone(), t.g.inv.craft[0].clone()), (some("emerald", 1), some("wheat", 10)), "拿到 1 个绿宝石，扣掉 20 个小麦");
    assert_eq!((offer(&t, id, 0).uses, offer(&t, id, 1).uses, t.v(id).xp), (0, 1, 4), "这一笔用过 1 次，多 2 点经验");
    close(&mut t.g, &mut t.w);
    assert_eq!((bag(&t, "wheat"), bag(&t, "emerald")), (10, 1), "少 20 个小麦、多 1 个绿宝石");
}

/// 能力 villager-trading / 需求「买东西」 / 场景「一次换光」
#[test]
fn 一次换光() {
    let mut t = town(Flat::default(), MORNING);
    let id = farmer(&mut t, vec![wheat_offer()]);
    t.g.inv.items[9] = some("wheat", 64);
    open(&mut t, id);
    // 自己拿起来放进去，不选哪一笔
    press(&mut t, SlotRef::Inv(9), ContainerInput::Pickup);
    press(&mut t, SlotRef::Craft(0), ContainerInput::Pickup);
    assert_eq!((t.g.inv.craft[0].clone(), t.g.inv.carried.clone()), (some("wheat", 64), None), "前提：格子里有 64 个");
    press(&mut t, SlotRef::Result, ContainerInput::QuickMove);
    assert_eq!((offer(&t, id, 0).uses, bag(&t, "emerald")), (3, 3), "换 3 次");
    assert_eq!(t.g.inv.craft[0], some("wheat", 4), "剩 4 个在格子里");
    assert_eq!(t.g.menu.result, None, "不够再换一次");
}

/// 能力 villager-trading / 需求「买东西」 / 场景「卖光」（界面上的叉在截图自测里看）
#[test]
fn 卖光() {
    let mut t = town(Flat::default(), MORNING);
    let mut o = wheat_offer();
    o.uses = 15;
    let id = farmer(&mut t, vec![o]);
    t.g.inv.items[9] = some("wheat", 64);
    open(&mut t, id);
    choose(&mut t, 0);
    assert_eq!(t.g.menu.result, some("emerald", 1), "前提：还能换最后一次");
    press(&mut t, SlotRef::Result, ContainerInput::QuickMove);
    assert_eq!((offer(&t, id, 0).uses, bag(&t, "emerald")), (16, 1), "只换了最后一次");
    assert_eq!((t.g.inv.craft[0].clone(), t.g.menu.result.clone()), (some("wheat", 44), None), "小麦还够，结果格是空的");
    choose(&mut t, 0);
    assert_eq!((t.g.inv.craft[0].clone(), t.g.menu.result.clone()), (some("wheat", 44), None), "再选一次也一样");
    tick(&mut t);
    assert!(seen(&t.g).offers.0[0].is_out_of_stock(), "界面知道卖光了");
}

/// 能力 villager-trading / 需求「买东西」 / 场景「别人正在交易」
#[test]
fn 别人正在交易() {
    let mut t = town(Flat::default(), MORNING);
    let id = farmer(&mut t, vec![wheat_offer()]);
    let yi = join(&mut t);
    let theirs = |t: &mut Town| t.g.as_player(yi, |g| g.menu.menu).expect("乙在场");
    let trader = |t: &Town| t.v(id).trading.map(|p| p.0);
    open(&mut t, id);
    assert_eq!(trader(&t), Some(PLAYER), "前提：在和甲交易");
    click_as(&mut t, yi, id);
    ticks(&mut t, 3);
    assert_eq!(theirs(&mut t), None, "乙的界面不打开");
    assert!(is_open(&t.g, id) && trader(&t) == Some(PLAYER), "甲的还开着");

    // 对照：甲关上以后，乙同样点一下就打开
    close(&mut t.g, &mut t.w);
    click_as(&mut t, yi, id);
    tick(&mut t);
    assert!(theirs(&mut t).is_some(), "甲走了就轮到乙");
    assert_eq!(trader(&t), Some(yi));
}

/// 能力 villager-trading / 需求「买东西」 / 场景「东西还回来」
#[test]
fn 东西还回来() {
    let mut t = town(Flat::default(), MORNING);
    let id = farmer(&mut t, vec![wheat_offer()]);
    t.g.inv.items[9] = some("wheat", 30);
    open(&mut t, id);
    choose(&mut t, 0);
    assert_eq!((t.g.inv.craft[0].clone(), bag(&t, "wheat")), (some("wheat", 30), 0), "前提：小麦在要付的格子里");
    close(&mut t.g, &mut t.w);
    assert_eq!((t.g.inv.craft[0].clone(), bag(&t, "wheat")), (None, 30), "回到物品栏");
    assert!(t.g.drops.list.is_empty(), "没掉在地上");
    assert_eq!((t.v(id).trading, offer(&t, id, 0).uses), (None, 0), "没做成交易");
}

/// 能力 villager-trading / 需求「买东西」 / 场景「没有职业的」
#[test]
fn 没有职业的() {
    let mut t = town(Flat::default(), MORNING);
    let with = summon(&mut t, r#"{Offers:{Recipes:[{buy:{id:"minecraft:wheat",count:3},sell:{id:"minecraft:emerald",count:1}}]}}"#);
    assert_eq!(t.v(with).profession, NONE, "前提：没有职业");
    open(&mut t, with);
    assert_eq!((seen(&t.g).offers.0.len(), price(&t.g)), (1, 3), "命令给的那一笔");
    close(&mut t.g, &mut t.w);

    let without = summon(&mut t, "{}");
    assert_eq!((t.v(without).profession, t.v(without).unhappy), (NONE, 0), "前提：没有职业，没在摇头");
    t.click(without);
    // `AbstractVillager.setUnhappyCounter(40)`
    assert_eq!(t.v(without).unhappy, 40, "摇头");
    assert_eq!(tick(&mut t), ["no"], "出一声");
    assert!(t.g.menu.menu.is_none(), "没打开界面");
    assert_eq!(t.v(without).trading, None);
}

/// 能力 villager-trading / 需求「买东西」 / 场景「起了名字的」
#[test]
fn 起了名字的() {
    let mut t = town(Flat::default(), MORNING);
    let farmer = r#"VillagerData:{type:"minecraft:plains",profession:"minecraft:farmer",level:1},Xp:2"#;
    let bob = summon(&mut t, &format!(r#"{{{farmer},CustomName:"Bob"}}"#));
    assert_eq!((t.v(bob).profession, t.mob(bob).kind), (FARMER, kind("villager")), "前提：是农民");
    open(&mut t, bob);
    assert_eq!(t.g.menu.label, Some(Text::literal("Bob")), "标题是名字");
    close(&mut t.g, &mut t.w);

    // 对照：没起名字的是职业
    let other = summon(&mut t, &format!("{{{farmer}}}"));
    open(&mut t, other);
    assert_eq!(t.g.menu.label, Some(Text::key("entity.minecraft.villager.farmer")), "标题是职业");
}

/// 能力 villager-trading / 需求「买东西」 / 场景「放不下」
#[test]
fn 放不下() {
    let mut t = town(Flat::default(), MORNING);
    let id = farmer(&mut t, vec![bread_offer()]);
    t.g.inv.items[9] = some("emerald", 5);
    open(&mut t, id);
    choose(&mut t, 0);
    assert_eq!(t.g.inv.craft[0], some("emerald", 5), "前提：绿宝石在要付的格子里");
    // 只剩一格放得下 2 个面包，别的都满了
    t.g.inv.items.fill(some("stone", 64));
    t.g.inv.items[20] = some("bread", 62);
    press(&mut t, SlotRef::Result, ContainerInput::QuickMove);
    assert_eq!(bag(&t, "bread"), 64, "得到 2 个");
    assert_eq!((offer(&t, id, 0).uses, t.g.inv.craft[0].clone()), (1, some("emerald", 4)), "用过 1 次");
    assert_eq!(t.g.inv.carried, None);
    tick(&mut t);
    assert!(t.g.drops.list.is_empty(), "另外 4 个没了，不掉在地上");
}

/// 能力 villager-trading / 需求「买东西」 / 场景「答应和摇头」
#[test]
fn 答应和摇头() {
    let mut t = town(Flat::default(), MORNING);
    let id = farmer(&mut t, vec![wheat_offer(), bread_offer()]);
    t.g.inv.items[9] = some("wheat", 40);
    open(&mut t, id);
    assert_eq!(ticks(&mut t, 5), [""; 0], "前提：还没动，不出声");

    choose(&mut t, 0);
    assert_eq!(ticks(&mut t, 25), ["yes"], "付得起：答应一声");
    // 格子里放着小麦，选要绿宝石的
    assert_eq!((t.g.inv.craft[0].clone(), bag(&t, "emerald")), (some("wheat", 40), 0), "前提：付不起第二笔");
    choose(&mut t, 1);
    assert_eq!(ticks(&mut t, 25), ["no"], "付不起：不行的一声");

    choose(&mut t, 0);
    assert_eq!(ticks(&mut t, 25), ["yes"], "前提：隔了一秒，又答应一声");
    press(&mut t, SlotRef::Result, ContainerInput::Pickup);
    assert_eq!(offer(&t, id, 0).uses, 1, "前提：做成一笔");
    let mut heard = ticks(&mut t, 5);
    // 一秒里把剩下的 20 个又放一遍
    choose(&mut t, 0);
    assert_eq!((t.g.inv.craft[0].clone(), t.g.menu.result.clone()), (some("wheat", 20), some("emerald", 1)), "前提：又算了一次结果");
    heard.extend(ticks(&mut t, 25));
    assert_eq!(heard, [""; 0], "做成以后一秒里不出声");
}

// ---------------- 升级 ----------------

/// 能力 villager-trading / 需求「升级」 / 场景「学徒」
#[test]
fn 学徒() {
    let mut t = town(Flat::default(), MORNING);
    t._pack.level("farmer", 2, &[31, 32]);
    let out = t.g.execute("reload", PermissionLevel::Owners, &mut t.w);
    assert!(out.error.is_none(), "前提：reload 报错：{:?}", out.error);
    let id = farmer(&mut t, vec![wheat_offer()]);
    t.edit(id, |v| v.xp = 8);
    t.g.inv.items[9] = some("wheat", 20);
    open(&mut t, id);
    choose(&mut t, 0);
    assert_eq!((t.v(id).level, t.mob(id).effects.len()), (1, 0), "前提：一级，没有效果");
    press(&mut t, SlotRef::Result, ContainerInput::Pickup);
    assert_eq!((t.v(id).xp, t.v(id).level), (10, 2), "当场升一级");

    // 新的交易和效果在这一刻里办
    tick(&mut t);
    let offers = t.v(id).offers.clone().expect("有交易");
    let mut wheat: Vec<i32> = offers.0.iter().map(|o| o.base_cost_a.count()).collect();
    wheat.sort();
    assert_eq!(wheat, [20, 31, 32], "多了第二级的两笔");
    assert!(is_open(&t.g, id), "界面还开着");
    assert_eq!((seen(&t.g).offers, seen(&t.g).level), (offers, 2), "开着的界面里也有");
    let [e] = t.mob(id).effects[..] else { panic!("应正好有一个效果：{:?}", t.mob(id).effects) };
    // 加上的这一刻可能已经走掉 1 刻
    assert!(e.effect == Effect::Regeneration && e.amplifier == 0 && (199..=200).contains(&e.duration), "再生 10 秒：{e:?}");
}

/// 能力 villager-trading / 需求「升级」：没有 AI 的也一样当场升级、给新的交易和再生（26.3 `Villager.rewardTradeXp`）
#[test]
fn 没有ai的也升级() {
    let mut t = town(Flat::default(), MORNING);
    t._pack.level("farmer", 2, &[31, 32]);
    let out = t.g.execute("reload", PermissionLevel::Owners, &mut t.w);
    assert!(out.error.is_none(), "前提：reload 报错：{:?}", out.error);
    let id = summon(&mut t, "{NoAI:1b}");
    t.edit(id, |v| (v.profession, v.xp, v.offers) = (FARMER, 8, Some(MerchantOffers(vec![wheat_offer()]))));
    t.g.inv.items[9] = some("wheat", 20);
    open(&mut t, id);
    choose(&mut t, 0);
    press(&mut t, SlotRef::Result, ContainerInput::Pickup);
    tick(&mut t);
    let v = t.v(id);
    assert_eq!((v.level, v.offers.as_ref().map(|o| o.0.len())), (2, Some(3)), "二级，多了两笔");
    assert!(t.mob(id).effects.iter().any(|e| e.effect == Effect::Regeneration), "有再生效果");
}

// ---------------- 补货 ----------------

/// 能力 villager-trading / 需求「补货」 / 场景「一天两次」
#[test]
fn 一天两次() {
    const DAY: f64 = 24_000.0;
    // 从第 1 天开始：第 0 天换到第 1 天原版不算换了一天（`lastRestockCheckDay > 0`）
    let mut t = town(Flat::default(), DAY + WORK_TIME);
    t.room(at(0, 0), 5);
    t.set(&[(at(0, 0), block("composter"))]);
    let id = t.villager(at(2, 2));
    t.until(Activity::IDLE, FIND, "变成农民", |t| t.v(id).profession == FARMER);
    let mut sold_out = wheat_offer();
    sold_out.uses = sold_out.max_uses;
    t.edit(id, |v| v.offers = Some(MerchantOffers(vec![sold_out])));

    // 世界的时刻停着，一直是同一天；补上了就当场再卖光
    let mut restocked = Vec::new();
    for _ in 0..8000 {
        t.live(Activity::WORK);
        if offer(&t, id, 0).uses == 0 {
            restocked.push(t.g.lv.time);
            t.edit(id, |v| v.offers.as_mut().expect("有交易").0[0].uses = 16);
        }
    }
    let [first, second] = restocked[..] else { panic!("一天应补 2 次：{restocked:?}") };
    assert!(second - first > 2400, "两次隔开超过 2400 刻：{restocked:?}");

    t.g.time.set(2.0 * DAY + WORK_TIME);
    t.until(Activity::WORK, 3000, "隔天又补货", |t| offer(t, id, 0).uses == 0);
}

// ---------------- 交易要的物品 ----------------

/// 能力 villager-trading / 需求「交易要的物品」 / 场景「迷之炖菜」
#[test]
fn 迷之炖菜() {
    let mut t = town(Flat::default(), MORNING);
    let give = r#"give @s minecraft:suspicious_stew[minecraft:suspicious_stew_effects=[{id:"minecraft:night_vision",duration:100}]]"#;
    let out = t.g.execute(give, PermissionLevel::Owners, &mut t.w);
    assert!(out.error.is_none(), "前提：give 报错：{:?}", out.error);
    assert_eq!(t.g.inv.selected_stack().map(|s| (s.name(), s.count)), Some(("suspicious_stew", 1)), "前提：拿在手里");
    assert!(t.g.player.vitals.effects.is_empty(), "前提：身上没有效果");
    t.g.act(Action::UseItem, &mut t.w);
    // 吃一碗 32 刻
    let mut waited = 0;
    while t.g.player.vitals.effects.is_empty() {
        assert!(waited < 40, "40 刻里应吃完、得到效果");
        tick(&mut t);
        waited += 1;
    }
    let [(effect, duration, amplifier)] = t.g.player.vitals.effects[..] else { panic!("应正好有一个效果：{:?}", t.g.player.vitals.effects) };
    // 加上的这一刻可能已经走掉 1 刻
    assert!(effect == Effect::NightVision && amplifier == 0 && (99..=100).contains(&duration), "夜视 100 刻：{effect:?} {duration} {amplifier}");
    assert_eq!(t.g.inv.selected_stack(), some("bowl", 1), "手里剩一个碗");
}

/// 能力 villager-trading / 需求「交易要的物品」 / 场景「饱和的迷之炖菜」
#[test]
fn 饱和的迷之炖菜() {
    let mut t = town(Flat::default(), MORNING);
    let give = r#"give @s minecraft:suspicious_stew[minecraft:suspicious_stew_effects=[{id:"minecraft:saturation",duration:7}]]"#;
    let out = t.g.execute(give, PermissionLevel::Owners, &mut t.w);
    assert!(out.error.is_none(), "前提：give 报错：{:?}", out.error);
    (t.g.player.vitals.food, t.g.player.vitals.saturation) = (4, 0.0);
    t.g.act(Action::UseItem, &mut t.w);
    ticks(&mut t, 40);
    assert_eq!(t.g.inv.selected_stack(), some("bowl", 1), "前提：吃完了");
    // 炖菜自己 6 点，饱和每刻 1 点、7 刻
    assert_eq!(t.g.player.vitals.food, 17);
    assert!(t.g.player.vitals.saturation > 14.0, "饱和跟着加：{}", t.g.player.vitals.saturation);
}

/// 能力 villager-trading / 需求「买东西」 / 场景「一直扔」
#[test]
fn 一直扔() {
    let mut t = town(Flat::default(), MORNING);
    let id = farmer(&mut t, vec![wheat_offer()]);
    t.g.inv.items[9] = some("wheat", 64);
    open(&mut t, id);
    choose(&mut t, 0);
    let slot_num = t.g.menu.slots.iter().position(|s| *s == SlotRef::Result).expect("有结果格") as i16;
    t.g.act(Action::ContainerClick { container_id: t.g.menu.id, slot_num, button_num: 1, input: ContainerInput::Throw }, &mut t.w);
    let thrown: u32 = t.g.drops.list.iter().filter(|d| d.stack.name() == "emerald").map(|d| d.stack.count as u32).sum();
    assert_eq!((thrown, offer(&t, id, 0).uses, t.g.inv.craft[0].clone()), (3, 3, some("wheat", 4)), "Ctrl+Q 做到不够为止");
}

/// 能力 villager-trading / 需求「买东西」 / 场景「进度」
#[test]
fn 进度() {
    let mut t = town(Flat::default(), MORNING);
    for (id, item) in [("right", "emerald"), ("wrong", "bread")] {
        let conditions = format!(r#"{{"item": {{"items": "minecraft:{item}"}}}}"#);
        t._pack.write(&format!("data/t/advancement/{id}.json"), &format!(r#"{{"criteria": {{"x": {{"trigger": "minecraft:villager_trade", "conditions": {conditions}}}}}}}"#));
    }
    let out = t.g.execute("reload", PermissionLevel::Owners, &mut t.w);
    assert!(out.error.is_none(), "前提：reload 报错：{:?}", out.error);
    let id = farmer(&mut t, vec![wheat_offer()]);
    // 乙来换：他不是 0 号位的，算错人就算到甲头上
    let other = join(&mut t);
    let done = |t: &mut Town, who: u32, n: &str| t.g.as_player(who, |g| g.cmd.engine.advancement_done(&format!("t:{n}"))).flatten().expect("有这个进度");
    let act = |t: &mut Town, f: &dyn Fn(&Game) -> Action| {
        let Town { g, w, .. } = t;
        g.as_player(other, |g| {
            let a = f(g);
            g.act(a, w)
        })
        .expect("前提：在场");
    };
    t.g.as_player(other, |g| g.inv.items[9] = some("wheat", 20));
    click_as(&mut t, other, id);
    tick(&mut t);
    assert_eq!(t.g.as_player(other, |g| is_open(g, id)), Some(true), "前提：乙打开了");
    act(&mut t, &|g| Action::ContainerButtonClick { container_id: g.menu.id, button_id: 0 });
    tick(&mut t);
    assert!(!done(&mut t, other, "right"), "前提：还没成交");
    act(&mut t, &|g| {
        let slot_num = g.menu.slots.iter().position(|s| *s == SlotRef::Result).expect("有结果格") as i16;
        Action::ContainerClick { container_id: g.menu.id, slot_num, button_num: 0, input: ContainerInput::Pickup }
    });
    tick(&mut t);
    assert_eq!((done(&mut t, other, "right"), done(&mut t, other, "wrong")), (true, false), "换到绿宝石的那条算完成");
    assert!(!done(&mut t, PLAYER, "right"), "甲没有");
}

/// 能力 villager-trading / 需求「升级」 / 场景「升级以后马上存盘」
#[test]
fn 升级以后马上存盘() {
    let mut t = town(Flat::default(), MORNING);
    let librarian = PROFESSIONS.iter().position(|p| *p == "librarian").expect("有图书管理员") as u8;
    let id = t.villager(at(0, 0));
    let mut o = wheat_offer();
    o.xp = 10;
    t.edit(id, |v| (v.profession, v.offers) = (librarian, Some(MerchantOffers(vec![o]))));
    t.edit(id, |v| v.xp = 1);
    tick(&mut t);
    t.g.inv.items[9] = some("wheat", 20);
    open(&mut t, id);
    choose(&mut t, 0);
    press(&mut t, SlotRef::Result, ContainerInput::Pickup);
    // 一刻都没走
    assert_eq!((t.v(id).level, t.v(id).offers.as_ref().map(|o| o.0.len())), (2, Some(3)), "二级的两笔已经在了");
}
