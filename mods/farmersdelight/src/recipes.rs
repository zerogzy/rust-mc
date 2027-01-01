//! 厨锅（`farmersdelight:cooking`）和砧板（`farmersdelight:cutting`）的配方，从 `data/<命名空间>/recipe/` 读，别的模组也能加。

use modapi::{BlockId, Ids, Recipe, RecipeCx, RecipeType, Registrar, Slot, Stack, reg, rules};
use serde_json::Value;
use std::sync::OnceLock;

/// CookingPotRecipe。
pub struct Cooking {
    /// 每格要的，次序不管。
    pub ins: Vec<Ids>,
    pub out: Stack,
    /// 盛出来要的容器；没写的看成品自己的（碗、玻璃瓶），再没有就不用。
    container: Option<BlockId>,
    pub time: u16,
}

impl Cooking {
    pub fn vessel(&self) -> Option<BlockId> {
        self.container.or_else(|| rules().remainder(self.out.id).map(|s| s.id))
    }
}

impl Recipe for Cooking {
    fn matches(&self, input: &[Slot]) -> bool {
        let have: Vec<BlockId> = input.iter().flatten().map(|s| s.id).collect();
        self.ins.len() == have.len() && assign(&self.ins, &have, &mut vec![false; have.len()])
    }

    fn assemble(&self, _: &[Slot]) -> Slot {
        Some(self.out.clone())
    }
}

/// 每样材料都能分到不同的一格。
fn assign(ins: &[Ids], have: &[BlockId], used: &mut [bool]) -> bool {
    let Some((first, rest)) = ins.split_first() else { return true };
    (0..have.len()).any(|i| {
        if used[i] || !first.contains(&have[i]) {
            return false;
        }
        used[i] = true;
        let ok = assign(rest, have, used);
        used[i] = false;
        ok
    })
}

/// CuttingBoardRecipe。输入是 [板上的, 手里的工具]。
pub struct Cutting {
    pub item: Ids,
    pub tool: Ids,
    /// (成品, 每个有多大机会)。
    pub out: Vec<(Stack, f32)>,
    pub sound: Option<String>,
}

impl Recipe for Cutting {
    fn matches(&self, input: &[Slot]) -> bool {
        matches!(input, [Some(item), Some(tool)] if self.item.contains(&item.id) && self.tool.contains(&tool.id))
    }

    fn assemble(&self, _: &[Slot]) -> Slot {
        self.out.first().map(|o| o.0.clone())
    }
}

static COOKING: OnceLock<RecipeType<Cooking>> = OnceLock::new();
static CUTTING: OnceLock<RecipeType<Cutting>> = OnceLock::new();

pub fn cooking(input: &[Slot]) -> Option<&'static Cooking> {
    rules().recipe_for(*COOKING.get()?, input).map(|h| &h.value)
}

pub fn cutting(item: Stack, tool: Stack) -> Option<&'static Cutting> {
    rules().recipe_for(*CUTTING.get()?, &[Some(item), Some(tool)]).map(|h| &h.value)
}

fn list(v: &Value) -> Result<&Vec<Value>, String> {
    v.as_array().ok_or_else(|| format!("{v} 应当是一个列表"))
}

fn parse_cooking(v: &Value, cx: &RecipeCx) -> Result<Cooking, String> {
    let ins = list(&v["ingredients"])?.iter().map(|x| cx.ingredient(x)).collect::<Result<Vec<_>, _>>()?;
    let container = match v.get("container") {
        Some(c) => Some(cx.result(c)?.id),
        None => None,
    };
    Ok(Cooking { ins, out: cx.result(&v["result"])?, container, time: v["cookingtime"].as_u64().unwrap_or(200) as u16 })
}

fn parse_cutting(v: &Value, cx: &RecipeCx) -> Result<Cutting, String> {
    let out = list(&v["result"])?.iter().map(|r| Ok((cx.result(r.get("item").unwrap_or(r))?, r["chance"].as_f64().unwrap_or(1.0) as f32))).collect::<Result<Vec<_>, String>>()?;
    let first = list(&v["ingredients"])?.first().ok_or("没写切什么")?;
    // 工具是几样并在一起的：没装的模组的标签跳过
    let tool: Ids = list(&v["tool"])?.iter().filter_map(|t| cx.ingredient(t).ok()).flat_map(|l| l.into_vec()).collect();
    let sound = v["sound"]["sound_id"].as_str().or(v["sound"].as_str()).map(|s| s.trim_start_matches("minecraft:").to_owned());
    Ok(Cutting { item: cx.ingredient(first)?, tool, out, sound })
}

pub fn register(r: &mut Registrar) {
    let ty = r.recipe_type::<Cooking>("cooking");
    r.recipe_serializer("cooking", ty, parse_cooking);
    let _ = COOKING.set(ty);
    let ty = r.recipe_type::<Cutting>("cutting");
    r.recipe_serializer("cutting", ty, parse_cutting);
    let _ = CUTTING.set(ty);
}

/// 用掉一个以后剩下什么（CookingPotBlockEntity.INGREDIENT_REMAINDER_OVERRIDES 补上原版没写的）。
pub fn remainder(s: &Stack) -> Slot {
    rules().remainder(s.id).or_else(|| {
        let n = match s.name() {
            "powder_snow_bucket" | "axolotl_bucket" | "cod_bucket" | "pufferfish_bucket" | "salmon_bucket" | "tropical_fish_bucket" => "bucket",
            "suspicious_stew" | "mushroom_stew" | "rabbit_stew" | "beetroot_soup" => "bowl",
            "potion" | "splash_potion" | "lingering_potion" | "experience_bottle" => "glass_bottle",
            _ => return None,
        };
        Some(Stack::new(reg().item(n)?, 1))
    })
}
