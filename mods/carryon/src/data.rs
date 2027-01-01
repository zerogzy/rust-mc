//! 玩家身上的数据（openspec 变更 carryon-logic，design.md D6）。照 Carry On 2.12.4
//! `tschipp/carryon/common/carry/CarryOnData`（类型是 `CarryType`：方块、实体、玩家、没有）。
//! 改动：原件一份数据里装着全部，这里把要存档的（搬着什么）和不存档的（按键、要不要放下）分成两个附件；搬玩家没有移植。

use modapi::{AttachKey, AttachmentSyncHandler, AttachmentType, Attachments, BlockSnapshot, Cmd, Hands, Holder, MobSnap, Registrar, SyncHolder, SyncPlayer};
use serde::{Deserialize, Serialize};

/// 手上搬着什么。随存档。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub enum Carry {
    #[default]
    None,
    Block(BlockSnapshot),
    Entity(MobSnap),
}

impl Carry {
    pub fn is_none(&self) -> bool {
        matches!(self, Carry::None)
    }
}

/// `tschipp/carryon/carry/CarryOnDataSyncHandler`。改动：只发搬着什么，写成存档的 JSON（方块、物品写名字，两边编号不同也认得）。
struct CarrySync;

impl AttachmentSyncHandler<Carry> for CarrySync {
    /// 两个人都活着、都走过至少一刻。所以进来那一次不发，和原件一样：再按一下搬运键才看得见。
    fn send_to_player(&self, holder: &SyncHolder, to: &SyncPlayer) -> bool {
        let ready = |p: &SyncPlayer| p.player.alive() && p.tick_count > 0;
        matches!(holder, SyncHolder::Player(p) if ready(p)) && ready(to)
    }

    fn write(&self, value: &Carry, _: bool, out: &mut Vec<u8>) {
        // 经验结算记录只随服务端存档，不给旁观客户端。不能动原快照，放回炉子还用得上。
        let visible;
        let value = if let Carry::Block(b) = value && b.entity.as_ref().is_some_and(|e| !e.used.is_empty()) {
            let mut b = b.clone();
            if let Some(e) = &mut b.entity {
                std::sync::Arc::make_mut(e).used.clear();
            }
            visible = Carry::Block(b);
            &visible
        } else {
            value
        };
        match serde_json::to_vec(value) {
            Ok(v) => out.extend(v),
            Err(e) => eprintln!("carryon：搬着的东西写不出来，不发：{e}"),
        }
    }

    fn read(&self, data: &[u8], _: Option<&Carry>) -> Option<Carry> {
        serde_json::from_slice(data).ok()
    }
}

/// 不存档的那些。
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// 搬运键按着（`CarryOnData#isKeyPressed`，客户端的 `carryon:carry_key` 包设的）。
    pub key_pressed: bool,
    /// 下一刻把搬着的放在旁边。
    pub place: bool,
    /// 现在给移动速度加着几成（负的）。
    pub slowness: f32,
}

/// 两种附件的键。
#[derive(Clone, Copy)]
pub struct Data {
    pub carry: AttachKey<Carry>,
    pub state: AttachKey<State>,
}

impl Data {
    pub fn register(r: &mut Registrar) -> Self {
        Self {
            carry: r.attachment("carry", AttachmentType::builder(Carry::default).serialize().sync_with(CarrySync).build()),
            // 死后重来：速度修饰符重生后也没有了，按键在打开死亡界面时已经松开
            state: r.attachment("state", AttachmentType::builder(State::default).build()),
        }
    }

    pub fn set_carry(self, c: Carry) -> Cmd {
        Cmd::set_data(Holder::Player, self.carry, c)
    }

    pub fn set_state(self, s: State) -> Cmd {
        Cmd::set_data(Holder::Player, self.state, s)
    }

    /// 玩家搬着什么；没搬是 None。
    pub fn carried(self, player: &Attachments) -> Option<&Carry> {
        player.get(self.carry).filter(|c| !c.is_none())
    }

    /// 搬着东西时手占着；`hit` 是 `hitWhileCarrying`。
    pub fn hands(self, player: &Attachments, hit: bool) -> Hands {
        let busy = self.carried(player).is_some();
        Hands { busy, no_attack: busy && !hit }
    }
}
