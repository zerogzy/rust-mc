//! 科技模组的流体（FluidStack / FluidTank）。
//!
//! 流体按名字（"minecraft:water"、"immersiveengineering:creosote"……）换成小编号，存档存名字。
//! 流体标签（"c:ethanol"、"water"）按名字的路径部分认：c:X = 路径是 X 的流体（加几个别名）。

use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashMap;
use std::sync::LazyLock;

/// 有的流体（原版 `BuiltInRegistries.FLUID`）：装得进桶的，和方块表里登记的（源和流动的各算一种）。
/// 同原版，方块表定下来以后不再变，别处写来的名字不会加进去。
static NAMES: LazyLock<(Vec<&'static str>, HashMap<&'static str, u16>)> = LazyLock::new(|| {
    let mut t = (Vec::new(), HashMap::new());
    // 第 0 种是 minecraft:empty
    let placed = world::blocks::reg().fluids.iter().skip(1).flat_map(|d| [d.source.as_str(), d.flowing.as_str()]);
    for name in BUCKETS.iter().map(|b| b.1).filter(|n| !n.is_empty()).chain(placed) {
        t.1.entry(name).or_insert_with(|| {
            t.0.push(name);
            t.0.len() as u16
        });
    }
    t
});

/// 名字 → 编号；空的、没有这种流体的是 0。
pub fn fluid(name: &str) -> u16 {
    let id = |n: &str| NAMES.1.get(n).copied().unwrap_or(0);
    if name.contains(':') || name.is_empty() { id(name) } else { id(&format!("minecraft:{name}")) }
}

pub fn fluid_name(id: u16) -> &'static str {
    (id as usize).checked_sub(1).and_then(|i| NAMES.0.get(i).copied()).unwrap_or("")
}

pub fn water() -> u16 {
    fluid("minecraft:water")
}

/// 流体标签里有没有这种流体。
pub fn in_tag(tag: &str, id: u16) -> bool {
    if id == 0 {
        return false;
    }
    let name = fluid_name(id);
    let path = name.split_once(':').map_or(name, |x| x.1);
    let want = tag.strip_prefix("c:").or_else(|| tag.strip_prefix("minecraft:")).unwrap_or(tag);
    // 原版标签 water / lava 只有原版的
    if !tag.starts_with("c:") {
        return name == format!("minecraft:{want}");
    }
    path == want || ALIASES.iter().any(|&(t, p)| t == want && p == path)
}

/// c: 标签名和流体路径对不上的。
const ALIASES: [(&str, &str); 3] = [("crude_oil", "crudeoil"), ("plantoil", "plantoil"), ("creosote", "creosote")];

/// FluidType.getTemperature（K）：没写的 300。
pub fn temperature(id: u16) -> i32 {
    match fluid_name(id) {
        "minecraft:lava" => 1300,
        "mekanism:steam" => 373,
        "mekanism:hydrogen" => 20,
        "mekanism:oxygen" => 90,
        "mekanism:chlorine" => 207,
        "mekanism:sulfur_dioxide" => 263,
        "mekanism:sulfur_trioxide" => 318,
        "mekanism:hydrogen_chloride" => 188,
        "mekanism:ethene" => 169,
        "mekanism:sodium" => 371,
        "mekanism:superheated_sodium" => 2000,
        "mekanism:lithium" => 454,
        "mekanism:hydrofluoric_acid" => 190,
        "mekanism:uranium_oxide" => 3138,
        "mekanism:uranium_hexafluoride" => 337,
        _ => 300,
    }
}

/// 在 c:gaseous 标签里（三个模组各加了一种）。
pub fn gaseous(id: u16) -> bool {
    matches!(fluid_name(id), "immersiveengineering:acetaldehyde" | "immersivepetroleum:petroleum_gas" | "mekanism:steam")
}

/// 一份流体（FluidStack）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fs {
    pub fluid: u16,
    pub amount: i32,
    /// 带着压力（FLUID_PRESSURIZED，泵加压过的）：管道一次能送 1000 而不是 50。
    pub press: bool,
}

impl Fs {
    pub fn new(fluid: u16, amount: i32) -> Self {
        Self { fluid, amount, press: false }
    }

    /// copyFluidStackWithAmount
    pub fn with(self, amount: i32) -> Self {
        Self { amount, ..self }
    }

    pub fn is_empty(&self) -> bool {
        self.fluid == 0 || self.amount <= 0
    }
}

/// 一个储罐（FluidTank）：容量由用它的方块给。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tank {
    pub fluid: u16,
    pub amount: i32,
}

impl Tank {
    pub fn is_empty(&self) -> bool {
        self.amount <= 0
    }

    pub fn space(&self, cap: i32) -> i32 {
        (cap - self.amount).max(0)
    }

    pub fn stack(&self) -> Fs {
        if self.amount > 0 { Fs::new(self.fluid, self.amount) } else { Fs::default() }
    }

    /// FluidTank.fill：装进去多少。
    pub fn fill(&mut self, f: Fs, cap: i32, exec: bool) -> i32 {
        if f.is_empty() || (self.amount > 0 && self.fluid != f.fluid) {
            return 0;
        }
        let n = f.amount.min(self.space(cap));
        if exec && n > 0 {
            self.fluid = f.fluid;
            self.amount += n;
        }
        n
    }

    /// FluidTank.drain：倒出来多少。
    pub fn drain(&mut self, max: i32, exec: bool) -> Fs {
        let n = max.min(self.amount).max(0);
        let out = Fs::new(self.fluid, n);
        if exec && n > 0 {
            self.amount -= n;
            if self.amount == 0 {
                self.fluid = 0;
            }
        }
        if n > 0 { out } else { Fs::default() }
    }
}

impl Serialize for Tank {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        (fluid_name(self.fluid), self.amount).serialize(s)
    }
}

/// 没有这种流体时读不出来（`FluidStack` 的 CODEC、STREAM_CODEC）：物品上带的、网上发来的都是这样。
impl<'de> Deserialize<'de> for Tank {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let (n, amount) = <(String, i32)>::deserialize(d)?;
        read(&n, amount).ok_or_else(|| D::Error::custom(format!("没有这样的流体：{n} {amount}")))
    }
}

/// 流体要有、量不能是负的；没写流体的只能是空的。
fn read(name: &str, amount: i32) -> Option<Tank> {
    let fluid = fluid(name);
    (amount == 0 && name.is_empty() || amount >= 0 && fluid != 0).then_some(Tank { fluid, amount })
}

/// 放着的方块的储罐：读不出来的那个当空的，别的照读（`FluidStack.parseOptional`）。
pub(super) fn placed<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Tank>, D::Error> {
    let l = Vec::<(String, i32)>::deserialize(d)?;
    Ok(l.into_iter().map(|(n, amount)| read(&n, amount).unwrap_or_default()).collect())
}

/// 装满流体的桶：物品名 → 流体名（导出的物品里所有 *_bucket，加原版的）。
const BUCKETS: [(&str, &str); 46] = [
    ("water_bucket", "minecraft:water"),
    ("lava_bucket", "minecraft:lava"),
    ("hydrogen_bucket", "mekanism:hydrogen"),
    ("oxygen_bucket", "mekanism:oxygen"),
    ("chlorine_bucket", "mekanism:chlorine"),
    ("sulfur_dioxide_bucket", "mekanism:sulfur_dioxide"),
    ("sulfur_trioxide_bucket", "mekanism:sulfur_trioxide"),
    ("sulfuric_acid_bucket", "mekanism:sulfuric_acid"),
    ("hydrogen_chloride_bucket", "mekanism:hydrogen_chloride"),
    ("hydrofluoric_acid_bucket", "mekanism:hydrofluoric_acid"),
    ("uranium_oxide_bucket", "mekanism:uranium_oxide"),
    ("uranium_hexafluoride_bucket", "mekanism:uranium_hexafluoride"),
    ("ethene_bucket", "mekanism:ethene"),
    ("sodium_bucket", "mekanism:sodium"),
    ("superheated_sodium_bucket", "mekanism:superheated_sodium"),
    ("brine_bucket", "mekanism:brine"),
    ("lithium_bucket", "mekanism:lithium"),
    ("steam_bucket", "mekanism:steam"),
    ("heavy_water_bucket", "mekanism:heavy_water"),
    ("nutritional_paste_bucket", "mekanism:nutritional_paste"),
    ("creosote_bucket", "immersiveengineering:creosote"),
    ("plantoil_bucket", "immersiveengineering:plantoil"),
    ("ethanol_bucket", "immersiveengineering:ethanol"),
    ("biodiesel_bucket", "immersiveengineering:biodiesel"),
    ("high_power_biodiesel_bucket", "immersiveengineering:high_power_biodiesel"),
    ("concrete_bucket", "immersiveengineering:concrete"),
    ("herbicide_bucket", "immersiveengineering:herbicide"),
    ("redstone_acid_bucket", "immersiveengineering:redstone_acid"),
    ("acetaldehyde_bucket", "immersiveengineering:acetaldehyde"),
    ("phenolic_resin_bucket", "immersiveengineering:phenolic_resin"),
    ("crudeoil_bucket", "immersivepetroleum:crudeoil"),
    ("diesel_sulfur_bucket", "immersivepetroleum:diesel_sulfur"),
    ("diesel_bucket", "immersivepetroleum:diesel"),
    ("lubricant_bucket", "immersivepetroleum:lubricant"),
    ("gasoline_bucket", "immersivepetroleum:gasoline"),
    ("naphtha_bucket", "immersivepetroleum:naphtha"),
    ("benzol_bucket", "immersivepetroleum:benzol"),
    ("petroleum_gas_bucket", "immersivepetroleum:petroleum_gas"),
    ("kerosene_bucket", "immersivepetroleum:kerosene"),
    ("napalm_bucket", "immersivepetroleum:napalm"),
    ("bioethanol_bucket", "mekanismgenerators:bioethanol"),
    ("deuterium_bucket", "mekanismgenerators:deuterium"),
    ("fusion_fuel_bucket", "mekanismgenerators:fusion_fuel"),
    ("tritium_bucket", "mekanismgenerators:tritium"),
    ("milk_bucket", ""),
    ("powder_snow_bucket", ""),
];

/// 桶物品（我们的名字，撞名的带了前缀）。
fn bucket_item(name: &str) -> Option<world::BlockId> {
    let r = world::blocks::reg();
    r.item(name).or_else(|| ["ie_", "ip_", "mek_", "mekgen_"].iter().find_map(|p| r.item(&format!("{p}{name}"))))
}

/// 装着流体的桶 → 流体。
pub fn bucket_fluid(item: world::BlockId) -> Option<u16> {
    let n = world::blocks::reg().items.iter().find(|i| i.id == item)?.name;
    let n = ["ie_", "ip_", "mek_", "mekgen_"].iter().find_map(|p| n.strip_prefix(p)).unwrap_or(n);
    BUCKETS.iter().find(|b| b.0 == n && !b.1.is_empty()).map(|b| fluid(b.1))
}

/// 流体 → 装满它的桶。
pub fn bucket_of(f: u16) -> Option<world::BlockId> {
    let name = fluid_name(f);
    BUCKETS.iter().find(|b| b.1 == name).and_then(|b| bucket_item(b.0))
}

/// FluidUtils.fillFluidContainer（只认桶）：slot_in 的空桶装满 1000，放进 slot_out。
pub fn fill_container(tank: &mut Tank, items: &mut [crate::item::Slot], slot_in: usize, slot_out: usize) -> bool {
    let Some(s) = items[slot_in].clone() else { return false };
    if world::blocks::reg().items.iter().find(|i| i.id == s.id).map(|i| i.name) != Some("bucket") || tank.amount < 1000 {
        return false;
    }
    let Some(full) = bucket_of(tank.fluid) else { return false };
    match items[slot_out].clone() {
        None => items[slot_out] = Some(crate::item::Stack::new(full, 1)),
        Some(o) if o.id == full && o.count < 1 => items[slot_out] = Some(crate::item::Stack::new(full, o.count + 1)),
        _ => return false,
    }
    tank.drain(1000, true);
    items[slot_in] = s.with(s.count - 1);
    true
}

/// FluidUtils.interactWithFluidHandler（只认桶）：空桶从罐里舀 1000；满桶倒进罐里。返回动了没有。
pub fn bucket_use(tank: &mut Tank, cap: i32, h: &mut crate::uses::Hand, can_fill: bool, can_drain: bool) -> bool {
    let Some(s) = h.held.clone() else { return false };
    let name = crate::item::name(s.id);
    if name == "bucket" {
        if !can_drain || tank.amount < 1000 {
            return false;
        }
        let Some(full) = bucket_of(tank.fluid) else { return false };
        tank.drain(1000, true);
        if !h.creative {
            *h.held = s.with(s.count - 1);
            let filled = crate::item::Stack::new(full, 1);
            if h.held.is_none() {
                *h.held = Some(filled);
            } else {
                h.give.push(filled);
            }
        }
        return true;
    }
    let Some(f) = bucket_fluid(s.id) else { return false };
    if !can_fill || tank.clone().fill(Fs::new(f, 1000), cap, false) != 1000 {
        return false;
    }
    tank.fill(Fs::new(f, 1000), cap, true);
    if !h.creative {
        *h.held = Some(crate::item::Stack::named("bucket", 1).unwrap());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_fluid() {
        use crate::tech::{Tech, data_from_text, data_readable};
        let item = |n: &str| format!(r#"{{"Fluid":["{n}",5]}}"#);
        assert!(data_readable(&item("minecraft:water")));
        assert!(data_from_text(&item("minecraft:water")).is_some());
        for _ in 0..2 {
            assert!(!data_readable(&item("rmc_test:never_seen")));
            assert!(data_from_text(&item("rmc_test:never_seen")).is_none());
            assert_eq!(fluid("rmc_test:never_seen"), 0, "读过也不会变成有的");
        }
        assert!(!data_readable(r#"{"Fluid":["minecraft:water"]}"#));
        // 量是负的、没写流体却有量的也读不出来；空的读得出来
        for (tank, ok) in [(r#"["minecraft:water",-5]"#, false), (r#"["",5]"#, false), (r#"["",-5]"#, false), (r#"["",0]"#, true)] {
            assert_eq!(serde_json::from_str::<Tank>(tank).is_ok(), ok, "{tank}");
        }

        let t: Tech = serde_json::from_str(r#"{"energy":7,"tanks":[["rmc_test:never_seen",5],["minecraft:lava",6],["",0],["",5],["minecraft:lava",-6]]}"#).unwrap();
        let none = Tank::default();
        assert_eq!((t.energy, &t.tanks[..]), (7, &[none, Tank { fluid: fluid("lava"), amount: 6 }, none, none, none][..]));
    }

    /// 配方、油藏里写的流体都是有的（写错了现在是 0，机器会悄悄不动）。
    #[test]
    fn recipes_use_known_fluids() {
        use serde_json::Value;
        fn walk(v: &Value, out: &mut Vec<String>) {
            match v {
                Value::Object(m) => {
                    out.extend(m.get("fluid").and_then(Value::as_str).map(str::to_string));
                    out.extend(m.get("id").filter(|_| m.contains_key("amount")).and_then(Value::as_str).map(str::to_string));
                    m.values().for_each(|v| walk(v, out));
                }
                Value::Array(l) => l.iter().for_each(|v| walk(v, out)),
                _ => {}
            }
        }
        let mut names = Vec::new();
        walk(&serde_json::from_str(include_str!("../../data/tech_recipes.json")).unwrap(), &mut names);
        assert!(names.len() > 30, "前提：找得到流体，有 {} 个", names.len());
        for n in names {
            let n = n.trim_start_matches('?');
            let n = if n.contains(':') { n.to_string() } else { format!("immersiveengineering:{n}") };
            assert_ne!(fluid(&n), 0, "{n}");
        }
    }
}
