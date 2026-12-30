//! 模组的配方类型和序列化器（openspec 变更 mod-recipes-loot，design.md D1）。
//!
//! 照 26.3 的 `RecipeType`、`RecipeSerializer`、`Recipe`、`RecipeManager`：模组在 `init` 里登记类型和序列化器
//! （[`Registrar::recipe_type`]、[`Registrar::recipe_serializer`]），jar 里 `data/<命名空间>/recipe/` 的 json 按 `type` 交给
//! 序列化器，解析出来的放进规则表，用 [`Rules::recipes`]、[`Rules::recipe_for`]、[`Rules::recipe_by_id`] 查。

use crate::hooks::{DataTypes, Registrar};
use crate::item::{Slot, Stack};
use crate::rules::{Ids, Rules, jar};
use serde_json::Value;
use std::any::Any;
use std::cell::Cell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::Arc;
use world::Identifier;

/// 一条模组配方（26.3 `Recipe`）。`input` 是机器里的那几格，几格、什么次序由配方类型自己定。
pub trait Recipe: Send + Sync + 'static {
    /// 这几格的东西对不对得上（`Recipe.matches`）。
    fn matches(&self, input: &[Slot]) -> bool;
    /// 做出来的东西（`Recipe.assemble`）。
    fn assemble(&self, input: &[Slot]) -> Slot;
}

/// 登记过的配方类型（26.3 `RecipeType`）。
pub struct RecipeType<T> {
    pub id: Identifier,
    _t: PhantomData<fn() -> T>,
}

impl<T> Clone for RecipeType<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for RecipeType<T> {}

/// 一条配方和它的 id（26.3 `RecipeHolder`）。
pub struct RecipeHolder<T> {
    /// `<命名空间>:<recipe/ 下的路径>`。
    pub id: String,
    pub value: T,
}

/// 解析配方时用的（物品标签在里面）。
pub struct RecipeCx<'a> {
    tables: &'a Value,
    /// 用到了本项目砍掉的原版物品：这条不加载，也不写警告。
    cut: Cell<bool>,
}

impl<'a> RecipeCx<'a> {
    pub(crate) fn new(tables: &'a Value) -> Self {
        Self { tables, cut: Cell::new(false) }
    }

    fn note(&self, f: jar::Fail) -> String {
        match f {
            jar::Fail::Cut => {
                self.cut.set(true);
                "用到了没有收进来的原版物品".to_string()
            }
            jar::Fail::Bad(e) => e,
        }
    }

    /// 从上次问到现在有没有用到砍掉的原版物品。
    pub(crate) fn take_cut(&self) -> bool {
        self.cut.replace(false)
    }
}

impl RecipeCx<'_> {
    /// 材料（26.3 `Ingredient`）：物品 id、`#标签` 或 id 的列表，返回认得的物品。
    pub fn ingredient(&self, v: &Value) -> Result<Ids, String> {
        jar::ingredient_ids(self.tables, v).map_err(|f| self.note(f))
    }

    /// 产出（26.3 `ItemStackTemplate`）：`{id, count}`，`count` 缺省 1，范围 1～99。
    pub fn result(&self, v: &Value) -> Result<Stack, String> {
        jar::result_stack(v).map_err(|f| self.note(f))
    }
}

/// 按类型 id 放的配方：`Vec<RecipeHolder<T>>`。
pub(crate) type Custom = HashMap<Identifier, Box<dyn Any + Send + Sync>>;

/// 抹掉类型的序列化器：解析一条，放进 [`Custom`]。
pub(crate) type Parser = Arc<dyn Fn(&str, &Value, &RecipeCx, &mut Custom) -> Result<(), String> + Send + Sync>;

impl Registrar<'_> {
    /// 登记配方类型 `<模组 id>:<path>`（`RecipeType.register`）。重名时启动报错。
    pub fn recipe_type<T: Recipe>(&mut self, path: &str) -> RecipeType<T> {
        let Some(id) = self.own_id("配方类型", path) else { return RecipeType { id: Identifier::AIR, _t: PhantomData } };
        if self.ext::<DataTypes>().types.contains(&id) {
            self.error(format!("模组 {}：配方类型 {id} 登记了两次", self.mod_id()));
        } else {
            self.ext::<DataTypes>().types.push(id);
        }
        RecipeType { id, _t: PhantomData }
    }

    /// 登记序列化器 `<模组 id>:<path>`：json 的 `type` 是它的配方交给 `parse`，解析出来的归 `ty`。重名时启动报错。
    pub fn recipe_serializer<T: Recipe>(&mut self, path: &str, ty: RecipeType<T>, parse: impl Fn(&Value, &RecipeCx) -> Result<T, String> + Send + Sync + 'static) {
        let Some(id) = self.own_id("配方序列化器", path) else { return };
        if self.ext::<DataTypes>().serializers.iter().any(|s| s.0 == id) {
            self.error(format!("模组 {}：配方序列化器 {id} 登记了两次", self.mod_id()));
            return;
        }
        let parser: Parser = Arc::new(move |name, v, cx, all| {
            let value = parse(v, cx)?;
            let list = all.entry(ty.id).or_insert_with(|| Box::new(Vec::<RecipeHolder<T>>::new()));
            let list = list.downcast_mut::<Vec<RecipeHolder<T>>>().ok_or_else(|| format!("配方类型 {} 的内容类型对不上", ty.id))?;
            // 后面的 jar 盖掉前面同 id 的（资源包的规矩），位置不变
            match list.iter_mut().find(|h| h.id == name) {
                Some(h) => h.value = value,
                None => list.push(RecipeHolder { id: name.to_string(), value }),
            }
            Ok(())
        });
        self.ext::<DataTypes>().serializers.push((id, parser));
    }

    /// 官方 jar 的 `data/minecraft/recipe/<dir>/` 下的配方全部加载，按 `type` 交给登记的序列化器。
    pub fn official_recipes(&mut self, dir: &str) {
        let list = &mut self.ext::<DataTypes>().official_recipes;
        if !list.iter().any(|d| d == dir) {
            list.push(dir.to_string());
        }
    }
}

impl Rules {
    /// 这个类型的全部配方，按 jar 的文件名、jar 里的路径排。
    pub fn recipes<T: Recipe>(&self, ty: RecipeType<T>) -> &[RecipeHolder<T>] {
        self.custom.get(&ty.id).and_then(|l| l.downcast_ref::<Vec<RecipeHolder<T>>>()).map_or(&[], |l| l)
    }

    /// 第一条对得上的（`RecipeManager.getRecipeFor`）。
    pub fn recipe_for<T: Recipe>(&self, ty: RecipeType<T>, input: &[Slot]) -> Option<&RecipeHolder<T>> {
        self.recipes(ty).iter().find(|h| h.value.matches(input))
    }

    /// 按配方 id 查（`RecipeManager.byKey`）。
    pub fn recipe_by_id<T: Recipe>(&self, ty: RecipeType<T>, id: &str) -> Option<&RecipeHolder<T>> {
        self.recipes(ty).iter().find(|h| h.id == id)
    }
}
