//! 数据附件（openspec 变更 mod-registry，design.md D7）：模组把自己的数据挂在服务器、世界、玩家、方块实体上。
//!
//! 照 NeoForge `AttachmentType`（`builder(Supplier)`、`serialize(...)`、`copyOnDeath()`）和
//! `IAttachmentHolder`（`getData`、`hasData`、`setData`、`removeData`）。存档写法统一是 serde 转 JSON。
//!
//! - 附件类型在 `Registrar::attachment` 注册，登记在那一份 [`crate::hooks::Hooks`] 里（不是全局的）。
//! - 持有者是 `Level::shared` 的 `attachments`（整个服务器一份，openspec 变更 level-identity）、`Level::attachments`、`Player::attachments`、`BlockEntity::attachments`。
//! - 事件处理器只读（`Ctx::data`、`Ctx::has_data`），改用命令 `Cmd::SetData`。
//! - 发给客户端照 `AttachmentSync`、[`AttachmentSyncHandler`]（openspec 变更 net-player-attachments）：玩家的由服务端按
//!   [`Attachments::take_changes`] 发，生物的跟着 `Mob::mod_data`。

use glam::IVec3;
use std::any::Any;
use std::marker::PhantomData;
use std::sync::Arc;
use world::Identifier;

/// 附件的值要满足的条件：能 clone（命令里传值）、能跨线程、能转成 JSON（存档、比较）。
pub trait AttachData: Clone + Send + Sync + serde::Serialize + serde::de::DeserializeOwned + 'static {}
impl<T: Clone + Send + Sync + serde::Serialize + serde::de::DeserializeOwned + 'static> AttachData for T {}

/// 附件类型（NeoForge `AttachmentType`）：建默认值的方法、随不随存档、死后保留不保留。
pub struct AttachmentType<T> {
    pub(crate) default: fn() -> T,
    pub(crate) serialize: bool,
    pub(crate) copy_on_death: bool,
    pub(crate) sync: Option<Box<dyn AttachmentSyncHandler<T>>>,
}

/// 收附件的人，或者身上有附件的人。
#[derive(Clone, Copy)]
pub struct SyncPlayer<'a> {
    pub id: u32,
    pub player: &'a crate::player::Player,
    /// 进来或者重生以后走过几刻（`Entity.tickCount`）；进来、重生那一次给全部时是 0。
    pub tick_count: u32,
}

/// 要发的附件挂在谁身上（`IAttachmentHolder`）。
#[derive(Clone, Copy)]
pub enum SyncHolder<'a> {
    Player(SyncPlayer<'a>),
    Mob(&'a crate::mob::Mob),
}

impl SyncHolder<'_> {
    /// 就是收的这个人自己（`holder == to`）。
    pub fn is(&self, to: &SyncPlayer) -> bool {
        matches!(self, SyncHolder::Player(p) if p.id == to.id)
    }
}

/// 附件怎么发给客户端（NeoForge `AttachmentSyncHandler`）。设值、去掉、取默认值时新建都会自己发；直接改了已有的值，
/// 要调 [`Attachments::sync_data`]。
pub trait AttachmentSyncHandler<T>: Send + Sync + 'static {
    /// 发不发给看得见持有者的这个人。同一个持有者和人，答案应当一直一样。
    fn send_to_player(&self, holder: &SyncHolder, to: &SyncPlayer) -> bool {
        let _ = (holder, to);
        true
    }

    /// 写在 `out` 后面。`initial_sync` = 对方手里什么都没有，要写全；这时什么也没写就不发。不是的话只写一次，发给所有要发的人。
    /// 生物身上的每次都是全部。
    fn write(&self, value: &T, initial_sync: bool, out: &mut Vec<u8>);

    /// 客户端读。`previous` 是手里原来的值；返回 None 就去掉。
    fn read(&self, data: &[u8], previous: Option<&T>) -> Option<T>;
}

/// [`AttachmentBuilder::sync`] 给的两个函数。
struct Codec<T>(fn(&T, &mut Vec<u8>), fn(&[u8]) -> Option<T>);

impl<T: 'static> AttachmentSyncHandler<T> for Codec<T> {
    fn write(&self, value: &T, _: bool, out: &mut Vec<u8>) {
        (self.0)(value, out);
    }
    fn read(&self, data: &[u8], _: Option<&T>) -> Option<T> {
        (self.1)(data)
    }
}

/// [`AttachmentType::builder`] 返回的。
pub struct AttachmentBuilder<T> {
    ty: AttachmentType<T>,
}

impl<T: AttachData> AttachmentType<T> {
    /// `AttachmentType.builder(Supplier)`：第一次取时用 `default` 建。
    pub fn builder(default: fn() -> T) -> AttachmentBuilder<T> {
        AttachmentBuilder { ty: AttachmentType { default, serialize: false, copy_on_death: false, sync: None } }
    }
}

impl<T: AttachData> AttachmentBuilder<T> {
    /// `Builder#serialize`：随存档保存。
    pub fn serialize(mut self) -> Self {
        self.ty.serialize = true;
        self
    }

    /// `Builder#copyOnDeath`：玩家死后重生时留着原来的值。
    pub fn copy_on_death(mut self) -> Self {
        self.ty.copy_on_death = true;
        self
    }

    /// `Builder#sync(StreamCodec)`：发给看得见持有者的客户端，是玩家的话也发给他自己；客户端照样从 `Player::attachments`、
    /// `Mob::get_data` 读。方块实体和世界的还不发。
    pub fn sync(self, write: fn(&T, &mut Vec<u8>), read: fn(&[u8]) -> Option<T>) -> Self {
        self.sync_with(Codec(write, read))
    }

    /// `Builder#sync(AttachmentSyncHandler)`：还要管发给谁、只写变化的。
    pub fn sync_with(mut self, handler: impl AttachmentSyncHandler<T>) -> Self {
        self.ty.sync = Some(Box::new(handler));
        self
    }

    pub fn build(self) -> AttachmentType<T> {
        self.ty
    }
}

/// 一种附件类型的元数据（注册时建一份，整个进程不释放）。`Attachments` 里的每一项带着它，存档、clone、重生时不用回头查 `Hooks`。
#[doc(hidden)]
pub struct Meta {
    pub(crate) id: Identifier,
    pub(crate) ty: std::any::TypeId,
    pub(crate) serialize: bool,
    pub(crate) copy_on_death: bool,
    pub(crate) default: Box<dyn Fn() -> Box<dyn Value> + Send + Sync>,
    pub(crate) from_json: fn(serde_json::Value) -> Result<Box<dyn Value>, String>,
    pub(crate) from_any: fn(&(dyn Any + Send + Sync)) -> Option<Box<dyn Value>>,
    pub(crate) sync: Option<Box<dyn AnySync>>,
    /// 存档时写不出来已经警告过了（同一种附件只警告一次，自动存档不刷屏）。
    pub(crate) warned: std::sync::atomic::AtomicBool,
}

/// [`AttachmentSyncHandler`] 擦掉类型以后的样子。
pub(crate) trait AnySync: Send + Sync {
    fn send_to_player(&self, holder: &SyncHolder, to: &SyncPlayer) -> bool;
    fn write(&self, value: &dyn Any, initial_sync: bool, out: &mut Vec<u8>);
    fn read(&self, data: &[u8], previous: Option<&dyn Any>) -> Option<Box<dyn Value>>;
}

struct Erased<T>(Box<dyn AttachmentSyncHandler<T>>);

impl<T: AttachData> AnySync for Erased<T> {
    fn send_to_player(&self, holder: &SyncHolder, to: &SyncPlayer) -> bool {
        self.0.send_to_player(holder, to)
    }
    fn write(&self, value: &dyn Any, initial_sync: bool, out: &mut Vec<u8>) {
        self.0.write(value.downcast_ref().expect("附件的值类型不对"), initial_sync, out);
    }
    fn read(&self, data: &[u8], previous: Option<&dyn Any>) -> Option<Box<dyn Value>> {
        self.0.read(data, previous.and_then(|v| v.downcast_ref())).map(|v| Box::new(v) as Box<dyn Value>)
    }
}

/// 存在持有者里的值（类型擦掉了）。
#[doc(hidden)]
pub trait Value: Send + Sync {
    fn clone_box(&self) -> Box<dyn Value>;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn into_any(self: Box<Self>) -> Box<dyn Any>;
    /// 存档写法；写不出来（比如键不是字符串的 map）时返回原因。
    fn json(&self) -> Result<serde_json::Value, String>;
}

impl<T: AttachData> Value for T {
    fn clone_box(&self) -> Box<dyn Value> {
        Box::new(self.clone())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn into_any(self: Box<Self>) -> Box<dyn Any> {
        self
    }
    fn json(&self) -> Result<serde_json::Value, String> {
        serde_json::to_value(self).map_err(|e| e.to_string())
    }
}

impl Meta {
    /// 建一份元数据（`Registrar::attachment` 用）。
    pub(crate) fn of<T: AttachData>(id: Identifier, ty: AttachmentType<T>) -> &'static Meta {
        let default = ty.default;
        Box::leak(Box::new(Meta {
            id,
            ty: std::any::TypeId::of::<T>(),
            serialize: ty.serialize,
            copy_on_death: ty.copy_on_death,
            default: Box::new(move || Box::new(default())),
            from_json: |v| serde_json::from_value::<T>(v).map(|t| Box::new(t) as Box<dyn Value>).map_err(|e| e.to_string()),
            from_any: |a| a.downcast_ref::<T>().map(|t| Box::new(t.clone()) as Box<dyn Value>),
            sync: ty.sync.map(|h| Box::new(Erased(h)) as Box<dyn AnySync>),
            warned: std::sync::atomic::AtomicBool::new(false),
        }))
    }

    /// 附件类型的完整 id。
    pub fn id(&self) -> Identifier {
        self.id
    }
}

impl<T: AttachData> AttachKey<T> {
    /// 这种附件的默认值（`Ctx::data` 取不到时用）。
    pub(crate) fn default_value(&self) -> T {
        *(self.meta.default)().into_any().downcast::<T>().expect("附件类型的默认值类型不对")
    }

    /// 客户端收到的 `data` 是什么值。
    pub(crate) fn read_sync(&self, data: &[u8]) -> Option<T> {
        self.meta.sync.as_ref()?.read(data, None)?.into_any().downcast::<T>().ok().map(|v| *v)
    }
}

/// 注册过的附件类型（`DeferredHolder<AttachmentType<?>, AttachmentType<T>>`）：取值、设值时指明是哪种。
pub struct AttachKey<T> {
    pub(crate) meta: &'static Meta,
    _t: PhantomData<fn() -> T>,
}

impl<T> Clone for AttachKey<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for AttachKey<T> {}

impl<T> AttachKey<T> {
    pub(crate) fn new(meta: &'static Meta) -> Self {
        Self { meta, _t: PhantomData }
    }

    /// 完整 id。
    pub fn id(&self) -> Identifier {
        self.meta.id
    }

    /// 擦掉类型的键（命令里用）。
    pub fn erase(&self) -> AnyKey {
        AnyKey(self.meta)
    }
}

impl<T> std::fmt::Debug for AttachKey<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AttachKey({})", self.meta.id)
    }
}

impl<T> PartialEq for AttachKey<T> {
    fn eq(&self, o: &Self) -> bool {
        std::ptr::eq(self.meta, o.meta)
    }
}

impl AnyKey {
    /// 发不发给这个人；没登记怎么发的都不发。
    pub fn send_to_player(&self, holder: &SyncHolder, to: &SyncPlayer) -> bool {
        self.0.sync.as_ref().is_some_and(|s| s.send_to_player(holder, to))
    }
}

/// 擦掉类型的附件类型（`Cmd::SetData` 里，读档时按 id 查到的）。
#[derive(Clone, Copy)]
pub struct AnyKey(pub(crate) &'static Meta);

impl AnyKey {
    pub fn id(&self) -> Identifier {
        self.0.id
    }
}

impl std::fmt::Debug for AnyKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.id)
    }
}

impl PartialEq for AnyKey {
    fn eq(&self, o: &Self) -> bool {
        std::ptr::eq(self.0, o.0)
    }
}

/// 附件挂在哪（`Cmd::SetData` 指明持有者）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    /// 整个服务器，几个世界共用一份（原版写在主世界 `SavedData` 里、模组放在 `MinecraftServer` 上的）。
    /// 生物的事件里读不到，和 [`Self::Level`] 一样。
    Server,
    /// 世界（`Level`）。
    Level,
    /// 做这件事的玩家（事件里的 `actor`）。
    Player,
    /// 这一格的方块实体。
    BlockEntity(IVec3),
    /// 编号是这个的生物（mod-entity-ai design.md D7）。处理器里只读得到事件里那只的。
    Entity(u32),
}

/// 一个持有者上的附件（`AttachmentHolder`）。按注册顺序没有要求；空的时候不分配。
#[derive(Default)]
pub struct Attachments {
    items: Vec<(&'static Meta, Box<dyn Value>)>,
    /// 还没告诉客户端的。拷贝出来的不带。
    changes: Changes,
}

/// 上次取走以后要告诉客户端的（[`Attachments::take_changes`]）。
#[derive(Debug, Default)]
pub struct Changes {
    /// 换了一副身体：旧的都不算了，全部重发。
    pub reborn: bool,
    /// 设过、去掉过的，只有要发给客户端的那些，不重复。
    pub keys: Vec<AnyKey>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        !self.reborn && self.keys.is_empty()
    }
}

impl Attachments {
    /// 空的（不分配）。
    pub const fn new() -> Self {
        Self { items: Vec::new(), changes: Changes { reborn: false, keys: Vec::new() } }
    }

    fn touch(&mut self, m: &'static Meta) {
        if m.sync.is_some() && !self.changes.keys.contains(&AnyKey(m)) {
            self.changes.keys.push(AnyKey(m));
        }
    }

    /// `syncData`：直接改了已有的值以后调，发给客户端；没登记怎么发的什么也不做。
    pub fn sync_data<T>(&mut self, key: AttachKey<T>) {
        self.touch(key.meta);
    }

    /// 上次取走以后有哪些要告诉客户端。
    pub fn take_changes(&mut self) -> Changes {
        std::mem::take(&mut self.changes)
    }

    /// 全部要发给 `to` 的，逐个交出（名字，写出来的），照 `AttachmentSync.syncInitialAttachments`。
    pub fn sync_all(&self, holder: &SyncHolder, to: &SyncPlayer, mut f: impl FnMut(Identifier, Vec<u8>)) {
        for (m, v) in &self.items {
            let Some(s) = m.sync.as_ref().filter(|s| s.send_to_player(holder, to)) else { continue };
            let mut out = Vec::new();
            s.write((**v).as_any(), true, &mut out);
            if !out.is_empty() {
                f(m.id, out);
            }
        }
    }

    /// 变了的这一种写出来，None = 已经去掉了。
    pub fn sync_one(&self, key: AnyKey) -> Option<Vec<u8>> {
        let (s, i) = (key.0.sync.as_ref()?, self.find(key.0)?);
        let mut out = Vec::new();
        s.write((*self.items[i].1).as_any(), false, &mut out);
        Some(out)
    }

    /// 客户端收到的一种：读出来放进去，None 是去掉。`hooks` 是客户端自己的，不认得的写一条警告、跳过。
    pub fn receive(&mut self, hooks: &crate::hooks::Hooks, id: Identifier, data: Option<&[u8]>) {
        let Some((m, s)) = hooks.synced_attachment(id) else {
            return world::log::warn(&format!("服务器发来的附件类型 {id} 这边没有，跳过"));
        };
        let i = self.find(m);
        let new = data.and_then(|b| s.read(b, i.map(|i| (*self.items[i].1).as_any())));
        match new {
            Some(v) => _ = self.put(m, v),
            None => _ = i.map(|i| self.items.remove(i)),
        }
    }

    /// 一个也没有。
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// `getData`：还没有就用默认值建一个存下来再返回。
    pub fn get_data<T: AttachData>(&mut self, key: AttachKey<T>) -> &mut T {
        let i = match self.find(key.meta) {
            Some(i) => i,
            None => {
                self.touch(key.meta);
                self.items.push((key.meta, (key.meta.default)()));
                self.items.len() - 1
            }
        };
        self.items[i].1.as_any_mut().downcast_mut::<T>().expect("附件的值类型不对")
    }

    fn find(&self, m: &'static Meta) -> Option<usize> {
        self.items.iter().position(|(n, _)| std::ptr::eq(*n, m))
    }

    /// 放进去，返回原来的。
    fn put(&mut self, m: &'static Meta, v: Box<dyn Value>) -> Option<Box<dyn Value>> {
        match self.find(m) {
            Some(i) => Some(std::mem::replace(&mut self.items[i].1, v)),
            None => {
                self.items.push((m, v));
                None
            }
        }
    }

    /// 只读：有就返回，没有返回 None（不建）。
    pub fn get<T: AttachData>(&self, key: AttachKey<T>) -> Option<&T> {
        self.find(key.meta).and_then(|i| self.items[i].1.as_any().downcast_ref::<T>())
    }

    /// `hasData`：有没有（不建）。
    pub fn has_data<T>(&self, key: AttachKey<T>) -> bool {
        self.find(key.meta).is_some()
    }

    /// `setData`：整值替换，返回原来的值。
    pub fn set_data<T: AttachData>(&mut self, key: AttachKey<T>, v: T) -> Option<T> {
        self.touch(key.meta);
        self.put(key.meta, Box::new(v)).and_then(|o| o.into_any().downcast::<T>().ok()).map(|b| *b)
    }

    /// `removeData`：去掉，返回原来的值。
    pub fn remove_data<T: AttachData>(&mut self, key: AttachKey<T>) -> Option<T> {
        let i = self.find(key.meta)?;
        self.touch(key.meta);
        let (_, v) = self.items.remove(i);
        v.into_any().downcast::<T>().ok().map(|b| *b)
    }

    /// 执行 `Cmd::SetData`：从命令里的值 clone 一份放进去。值的类型和附件类型对不上时返回 false（什么也不改）。
    pub fn set_any(&mut self, key: AnyKey, v: &(dyn Any + Send + Sync)) -> bool {
        let Some(v) = (key.0.from_any)(v) else { return false };
        self.touch(key.0);
        self.put(key.0, v);
        true
    }

    /// 存档：只写注册时给了存档写法的，`{ "<id>": <JSON> }`；一个也没有时返回 None（存档里不写这个键）。
    /// 写不出来的不写进存档（不写成 null，免得读档时才发现），同一种附件第一次写不出来时写一条含附件 id 的警告。
    pub fn save(&self) -> Option<serde_json::Map<String, serde_json::Value>> {
        let map: serde_json::Map<_, _> = self
            .items
            .iter()
            .filter(|(m, _)| m.serialize)
            .filter_map(|(m, v)| match v.json() {
                Ok(j) => Some((m.id.to_string(), j)),
                Err(e) => {
                    if !m.warned.swap(true, std::sync::atomic::Ordering::Relaxed) {
                        world::log::warn(&format!("存档：附件 {} 写不出来（{e}），不存（同一种附件只说这一次）", m.id));
                    }
                    None
                }
            })
            .collect();
        (!map.is_empty()).then_some(map)
    }

    /// 读档：按 `hooks` 里登记的附件类型认 id。认不得的 id、读不出来的值写一条警告（含有那个 id）后跳过，
    /// 照 NeoForge `AttachmentHolder#deserializeAttachments`。
    pub fn load(map: &serde_json::Map<String, serde_json::Value>, hooks: &crate::hooks::Hooks) -> Self {
        let mut out = Self::new();
        for (id, v) in map {
            match hooks.attachment_type(id) {
                None => world::log::warn(&format!("读档：认不得附件类型 {id}，跳过")),
                // 照 deserializeAttachments：没有存档写法的类型不读，记一条错误
                Some(k) if !k.0.serialize => world::log::warn(&format!("读档：附件类型 {id} 不随存档，跳过")),
                Some(k) => match (k.0.from_json)(v.clone()) {
                    Ok(v) => {
                        out.put(k.0, v);
                    }
                    Err(e) => world::log::warn(&format!("读档：附件 {id} 读不出来（{e}），跳过")),
                },
            }
        }
        out
    }

    /// 玩家死后重生：去掉没标 `copy_on_death` 的（`copyOnDeath`）。
    pub fn on_death(&mut self) {
        self.items.retain(|(m, _)| m.copy_on_death);
        self.changes.reborn = true;
    }
}

impl Clone for Attachments {
    fn clone(&self) -> Self {
        Self { items: self.items.iter().map(|(m, v)| (*m, v.clone_box())).collect(), changes: Changes::default() }
    }
}

impl std::fmt::Debug for Attachments {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.items.iter().map(|(m, v)| (m.id.to_string(), v.json()))).finish()
    }
}

/// 两边挂着同样的附件类型、值转成 JSON 一样（不看先后）。
impl PartialEq for Attachments {
    fn eq(&self, o: &Self) -> bool {
        self.items.len() == o.items.len()
            && self.items.iter().all(|(m, v)| o.items.iter().any(|(n, w)| std::ptr::eq(*m, *n) && v.json() == w.json()))
    }
}

/// `Cmd::SetData` 里的新值。比较时比指针，打印时不打印内容（design.md D7）。
#[derive(Clone)]
pub struct Shared(pub Arc<dyn Any + Send + Sync>);

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("..")
    }
}

impl PartialEq for Shared {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

/// 事件上下文读附件的地方（`Ctx::with_data`）。没给的持有者读不到（`has_data` 是 false，`data` 是默认值）。
#[derive(Clone, Copy, Default)]
pub struct Sources<'w> {
    pub server: Option<&'w Attachments>,
    pub level: Option<&'w Attachments>,
    pub player: Option<&'w Attachments>,
    pub entities: Option<&'w world::fast::Map<IVec3, crate::level::BlockEntity>>,
    /// 事件里那只生物：(编号, 它的附件)。
    pub entity: Option<(u32, &'w Attachments)>,
    /// 世界里的生物（[`crate::level::Level::fire_near`] 触发的才有，carryon-logic design.md D1）。
    pub mobs: Option<&'w crate::mob::Mobs>,
    /// 见 [`crate::hooks::Ctx::is_client_side`]。
    pub client_side: bool,
}
