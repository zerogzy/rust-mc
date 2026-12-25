//! 走桥生物的模型层和渲染器（compat-bridge-4 design.md D6）。
//!
//! - 层：Java 的 `LayerDefinition` 是真数据，摊成数组拿过来，重建成引擎的 `LayerDefinition` 登记。
//! - 渲染器：每帧每只进一次 JVM（`rmc.bridge.Renders.frame`），模组的 `extractRenderState`、`getTextureLocation`、
//!   `setupAnim` 都在那一次里跑，贴图和每个零件的姿势一次拿回来，抄到引擎的零件上。
//! - 副本还没建的那一帧不画（整个模型不可见）。
//!
//! 本地方法的签名和 `rmc.bridge.Native` 一一对应。

use crate::mob::JavaMob;
use crate::native::{Class, Env, guard, text};
use crate::register::{self, leak};
use crate::vm::{self, method, strings};
use jni::NativeMethod;
use jni::objects::{JFloatArray, JIntArray, JObject, JObjectArray, JString, JValue};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRendererContext, EntityRenderersRegistrar, LivingEntityRenderState};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, ModelLayerLocation, ModelPart, PartDefinition, PartPose};
use modapi::{Identifier, Mob};
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::Ordering;

/// 一个零件在 `Renders.frame` 的结果里占几个数：9 个姿势、看不看得见。
const PER_PART: usize = 10;
/// 一个方块在 `Renders.layerData` 的结果里占几个数（`CubeDefinition.rmcNums`）。
const PER_CUBE: usize = 10;

fn once(said: &Mutex<Vec<String>>, what: &str, e: &str) {
    let mut s = said.lock().unwrap_or_else(|e| e.into_inner());
    if !s.iter().any(|x| x == what) {
        s.push(what.to_string());
        world::log::error(format!("兼容桥：{what} 出错（同样的错以后不再写）：{e}"));
    }
}

static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn class_call<R>(name: &str, sig: &str, args: impl for<'e> FnOnce(&mut jni::JNIEnv<'e>) -> jni::errors::Result<Vec<jni::sys::jvalue>>, out: impl for<'e> FnOnce(&mut jni::JNIEnv<'e>, JObject<'e>) -> jni::errors::Result<R>) -> Result<R, String> {
    let vm = vm::get().ok_or("JVM 没有启动")?;
    crate::UPCALLS.fetch_add(1, Ordering::Relaxed);
    vm.run(|env| {
        let c = vm.class(env, "rmc.bridge.Renders")?;
        let raw = args(env)?;
        let id = env.get_static_method_id(&c, name, sig)?;
        // SAFETY：方法 id 是按这个签名查到的，参数照签名给；这里用到的方法都返回对象
        let v = unsafe { env.call_static_method_unchecked(&c, id, jni::signature::ReturnType::Object, &raw)? };
        out(env, v.l()?)
    })
}

// ---------------- 层 ----------------

/// 从 Java 拿一个层的定义重建出来；出错写一次日志、给一个空的层。
fn layer(name: &str) -> LayerDefinition {
    read_layer(name).unwrap_or_else(|e| {
        once(&SAID, &format!("模型层 {name}"), &e);
        LayerDefinition::create(MeshDefinition::new(), 16, 16)
    })
}

fn read_layer(name: &str) -> Result<LayerDefinition, String> {
    let (names, parents, nums, tex) = class_call(
        "layerData",
        "(Ljava/lang/String;)[Ljava/lang/Object;",
        |env| {
            let s = env.new_string(name)?;
            Ok(vec![JValue::Object(&s).as_jni()])
        },
        |env, o| {
            let a = JObjectArray::from(o);
            let first = JObjectArray::from(env.get_object_array_element(&a, 0)?);
            let names = strings(env, &first)?;
            let p = JIntArray::from(env.get_object_array_element(&a, 1)?);
            let mut parents = vec![0; env.get_array_length(&p)? as usize];
            env.get_int_array_region(&p, 0, &mut parents)?;
            let n = JFloatArray::from(env.get_object_array_element(&a, 2)?);
            let mut nums = vec![0.0; env.get_array_length(&n)? as usize];
            env.get_float_array_region(&n, 0, &mut nums)?;
            let t = JIntArray::from(env.get_object_array_element(&a, 3)?);
            let mut tex = [0; 2];
            env.get_int_array_region(&t, 0, &mut tex)?;
            Ok((names, parents, nums, tex))
        },
    )?;
    let bad = || format!("层 {name} 的数据个数不对");
    if names.is_empty() || names.len() != parents.len() {
        return Err(bad());
    }
    // 先各自读成零件，再从后往前挂到父零件上（子零件都排在父零件后面）
    let mut parts: Vec<Option<PartDefinition>> = Vec::with_capacity(names.len());
    let mut at = 0;
    for _ in &names {
        let head = nums.get(at..at + 10).ok_or_else(bad)?;
        let pose = PartPose { x: head[0], y: head[1], z: head[2], x_rot: head[3], y_rot: head[4], z_rot: head[5], x_scale: head[6], y_scale: head[7], z_scale: head[8] };
        let count = head[9] as usize;
        at += 10;
        let mut cubes = CubeListBuilder::create();
        for _ in 0..count {
            let c = nums.get(at..at + PER_CUBE).ok_or_else(bad)?;
            cubes = cubes.tex_offs(c[0] as i32, c[1] as i32).mirror_if(c[9] != 0.0).add_box_grown(c[2], c[3], c[4], c[5], c[6], c[7], c[8]);
            at += PER_CUBE;
        }
        parts.push(Some(PartDefinition::new(cubes.get_cubes().to_vec(), pose)));
    }
    for i in (1..names.len()).rev() {
        let child = parts[i].take().ok_or_else(bad)?;
        let parent = usize::try_from(parents[i]).ok().filter(|&p| p < i).ok_or_else(bad)?;
        // 从后往前挂，子零件的顺序是反的；下面再翻回来
        parts[parent].as_mut().ok_or_else(bad)?.add_or_replace(&names[i], child);
    }
    let root = parts[0].take().ok_or_else(bad)?;
    let mut mesh = MeshDefinition::new();
    *mesh.get_root() = in_order(&root);
    Ok(LayerDefinition::create(mesh, tex[0].max(1) as u32, tex[1].max(1) as u32))
}

/// 子零件的顺序翻回登记的顺序（每一层都翻）。
fn in_order(p: &PartDefinition) -> PartDefinition {
    let mut out = PartDefinition::new(p.cubes.clone(), p.pose);
    for (name, child) in p.children().iter().rev() {
        out.add_or_replace(name, in_order(child));
    }
    out
}

fn location(name: &str) -> Result<ModelLayerLocation, String> {
    let (model, layer) = name.split_once('#').ok_or_else(|| format!("层名 {name} 不是 模型#层"))?;
    Ok(ModelLayerLocation::new(Identifier::parse(model).map_err(|e| format!("层名 {name} 不合法：{}", e.0))?, leak(layer)))
}

// ---------------- 渲染器 ----------------

/// 一个模型：引擎的零件树，姿势每帧从 Java 抄过来。
struct JavaModel {
    root: ModelPart,
    /// 这一帧的姿势（`Renders.frame` 的结果里这个模型的那一段）；None 是这一帧不画。
    pose: Option<Vec<f32>>,
}

fn apply(part: &mut ModelPart, pose: &[f32], at: &mut usize) {
    if let Some(p) = pose.get(*at..*at + PER_PART) {
        (part.x, part.y, part.z, part.x_rot, part.y_rot, part.z_rot) = (p[0], p[1], p[2], p[3], p[4], p[5]);
        (part.x_scale, part.y_scale, part.z_scale, part.visible) = (p[6], p[7], p[8], p[9] != 0.0);
    }
    *at += PER_PART;
    for (_, child) in part.children_mut() {
        apply(child, pose, at);
    }
}

impl EntityModel for JavaModel {
    fn root(&self) -> &ModelPart {
        &self.root
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.root
    }
    /// 模组的 `setupAnim` 已经在 `Renders.frame` 里跑过了，这里只把结果抄上去。
    fn setup_anim(&mut self, _state: &LivingEntityRenderState) {
        match self.pose.take() {
            Some(p) => apply(&mut self.root, &p, &mut 0),
            None => self.root.visible = false,
        }
    }
}

/// 这一帧 Java 那边算出来的东西。
#[derive(Default)]
struct Frame {
    /// 这只生物的副本；还没建是 None。
    handle: Option<i32>,
    partial_tick: f32,
    model: usize,
}

struct JavaRenderer {
    ty: String,
    slot: i32,
    models: Vec<JavaModel>,
    shadow: f32,
    /// 声明的贴图：jar 里 `assets/*/textures/entity/` 下的全部 png。
    declared: Vec<Identifier>,
    /// `Renders.frame` 说的第几张贴图 → 名字。
    textures: RefCell<Vec<Identifier>>,
    frame: RefCell<Frame>,
    /// 这一帧的姿势，等 `model` 交给模型。
    pose: RefCell<Option<Vec<f32>>>,
}

impl JavaRenderer {
    fn new(ctx: &mut EntityRendererContext, ty: &str) -> Result<Self, String> {
        let arg = |env: &mut jni::JNIEnv<'_>, v: i32| -> jni::errors::Result<Vec<jni::sys::jvalue>> {
            let _ = env;
            Ok(vec![JValue::Int(v).as_jni()])
        };
        let int = |env: &mut jni::JNIEnv<'_>, o: JObject<'_>| env.call_method(&o, "intValue", "()I", &[])?.i();
        let slot = class_call(
            "createBoxed",
            "(Ljava/lang/String;)Ljava/lang/Integer;",
            |env| {
                let s = env.new_string(ty)?;
                Ok(vec![JValue::Object(&s).as_jni()])
            },
            int,
        )?;
        let layers = class_call("models", "(I)[Ljava/lang/String;", |env| arg(env, slot), |env, o| strings(env, &JObjectArray::from(o)))?;
        let shadow = class_call("shadowBoxed", "(I)Ljava/lang/Float;", |env| arg(env, slot), |env, o| env.call_method(&o, "floatValue", "()F", &[])?.f())?;
        let models = layers.iter().map(|l| Ok(JavaModel { root: ctx.bake_layer(&location(l)?)?, pose: None })).collect::<Result<Vec<_>, String>>()?;
        if models.is_empty() {
            return Err(format!("类型 {ty} 的渲染器没有模型"));
        }
        let namespace = ty.split(':').next().unwrap_or_default();
        let declared = modjar::get().by_mod(namespace).map_or(Vec::new(), |j| {
            j.list("assets/")
                .iter()
                .filter_map(|n| {
                    let (ns, path) = n.strip_prefix("assets/")?.split_once('/')?;
                    (path.starts_with("textures/entity/") && path.ends_with(".png")).then(|| Identifier::of(ns, path).ok()).flatten()
                })
                .collect()
        });
        Ok(Self { ty: ty.to_string(), slot, models, shadow, declared, textures: RefCell::new(Vec::new()), frame: RefCell::default(), pose: RefCell::new(None) })
    }

    /// 进 Java 算这一帧：返回贴图。出错、副本还没建时是 None（这一帧不画）。
    fn compute(&self, s: &LivingEntityRenderState) -> Option<Identifier> {
        let mut f = self.frame.borrow_mut();
        *self.pose.borrow_mut() = None;
        let h = f.handle?;
        let flag = |b: bool| if b { 1.0 } else { 0.0 };
        let st = [
            s.age_in_ticks, s.body_rot, s.y_rot, s.x_rot, s.walk_animation_pos, s.walk_animation_speed, s.scale, s.age_scale, s.death_time,
            flag(s.is_baby), flag(s.has_red_overlay), f.partial_tick, flag(s.is_in_water),
        ];
        let slot = self.slot;
        let out = class_call(
            "frame",
            "(II[F)[F",
            |env| {
                let a = env.new_float_array(st.len() as i32)?;
                env.set_float_array_region(&a, 0, &st)?;
                Ok(vec![JValue::Int(slot).as_jni(), JValue::Int(h).as_jni(), JValue::Object(&a).as_jni()])
            },
            |env, o| {
                if o.is_null() {
                    return Ok(None);
                }
                let a = JFloatArray::from(o);
                let mut v = vec![0.0; env.get_array_length(&a)? as usize];
                env.get_float_array_region(&a, 0, &mut v)?;
                Ok(Some(v))
            },
        );
        let v = match out {
            Ok(v) => v?,
            Err(e) => {
                once(&SAID, &format!("生物 {} 的渲染器", self.ty), &e);
                return None;
            }
        };
        let (texture, model) = (*v.first()? as usize, *v.get(1)? as usize);
        f.model = model.min(self.models.len() - 1);
        let id = self.texture(texture)?;
        *self.pose.borrow_mut() = Some(v[2..].to_vec());
        Some(id)
    }

    fn texture(&self, index: usize) -> Option<Identifier> {
        if let Some(&t) = self.textures.borrow().get(index) {
            return Some(t);
        }
        // 贴图是按出现的先后编号的，新的一定排在最后
        let slot = self.slot;
        let name = class_call(
            "texture",
            "(II)Ljava/lang/String;",
            |_| Ok(vec![JValue::Int(slot).as_jni(), JValue::Int(index as i32).as_jni()]),
            |env, o| Ok(String::from(env.get_string(&JString::from(o))?)),
        );
        match name.and_then(|n| Identifier::parse(&n).map_err(|e| format!("贴图名 {n} 不合法：{}", e.0))) {
            Ok(id) => {
                let mut all = self.textures.borrow_mut();
                if all.len() == index {
                    all.push(id);
                }
                Some(id)
            }
            Err(e) => {
                once(&SAID, &format!("生物 {} 的贴图", self.ty), &e);
                None
            }
        }
    }
}

impl EntityRenderer for JavaRenderer {
    fn textures(&self) -> Vec<Identifier> {
        self.declared.clone()
    }
    fn extract_render_state(&mut self, mob: &Mob, _state: &mut LivingEntityRenderState, partial_tick: f32) {
        // 模组的 extractRenderState 要引擎填好的状态，等 get_texture_location 拿到状态时一起做
        *self.frame.borrow_mut() = Frame { handle: mob.data::<JavaMob>().and_then(JavaMob::handle), partial_tick, model: 0 };
    }
    fn get_texture_location(&self, state: &LivingEntityRenderState) -> Identifier {
        self.compute(state).or_else(|| self.declared.first().copied()).unwrap_or(Identifier::AIR)
    }
    fn model(&mut self, _state: &LivingEntityRenderState) -> &mut dyn EntityModel {
        let i = self.frame.borrow().model;
        let m = &mut self.models[i];
        m.pose = self.pose.borrow_mut().take();
        m
    }
    fn shadow_radius(&self) -> f32 {
        self.shadow
    }
}

// ---------------- Java → 引擎 ----------------

pub fn methods() -> Vec<NativeMethod> {
    vec![
        method("registerLayer", "(Ljava/lang/String;Ljava/lang/String;)V", register_layer as *mut c_void),
        method("registerRenderer", "(Ljava/lang/String;)V", register_renderer as *mut c_void),
    ]
}

extern "system" fn register_layer<'a>(mut env: Env<'a>, _: Class<'a>, model: JString<'a>, layer_name: JString<'a>) {
    guard(&mut env, |env| {
        let name = format!("{}#{}", text(env, &model)?, text(env, &layer_name)?);
        let at = location(&name)?;
        register::with(|r| r.register_layer_definition(at, move || layer(&name)))
    })
}

extern "system" fn register_renderer<'a>(mut env: Env<'a>, _: Class<'a>, ty: JString<'a>) {
    guard(&mut env, |env| {
        let ty = text(env, &ty)?;
        let key = crate::mob::key_named(&ty).ok_or_else(|| format!("渲染器：{ty} 不是这个模组这次注册的走桥生物"))?;
        register::with(|r| r.register_entity_renderer(key, move |ctx: &mut EntityRendererContext| {
            let made = JavaRenderer::new(ctx, &ty).map_err(|e| format!("造 {ty} 的渲染器失败：{e}"))?;
            Ok(Box::new(made) as Box<dyn EntityRenderer>)
        }))
    })
}
