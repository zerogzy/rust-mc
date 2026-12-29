package rmc.bridge;

import java.lang.reflect.Constructor;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.BiFunction;
import java.util.function.Function;
import net.minecraft.client.gui.screens.MenuScreens;
import net.minecraft.resources.Identifier;
import com.mojang.serialization.MapCodec;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.minecraft.world.inventory.MenuType;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.CreativeModeTabs;
import net.neoforged.neoforge.event.BuildCreativeModeTabContentsEvent;
import net.neoforged.neoforge.event.entity.EntityAttributeCreationEvent;
import net.neoforged.neoforge.event.entity.RegisterSpawnPlacementsEvent;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.neoforged.api.distmarker.Dist;
import net.neoforged.bus.api.Event;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.DeferredWorkQueue;
import net.neoforged.fml.ModContainer;
import net.neoforged.fml.ModList;
import net.neoforged.fml.javafmlmod.FMLModContainer;
import net.neoforged.neoforge.common.world.BiomeModifier;
import net.neoforged.fml.common.EventBusSubscriber;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.config.ModConfig;
import net.neoforged.fml.event.config.ModConfigEvent;
import net.neoforged.fml.event.lifecycle.FMLClientSetupEvent;
import net.neoforged.fml.event.lifecycle.FMLCommonSetupEvent;
import net.neoforged.fml.event.lifecycle.FMLLoadCompleteEvent;
import net.neoforged.neoforge.capabilities.RegisterCapabilitiesEvent;
import net.neoforged.neoforge.client.event.EntityRenderersEvent;
import net.neoforged.neoforge.client.event.RegisterMenuScreensEvent;
import net.neoforged.neoforge.client.network.event.RegisterClientPayloadHandlersEvent;
import net.neoforged.neoforge.common.ModConfigSpec;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.network.event.RegisterPayloadHandlersEvent;
import net.neoforged.neoforge.registries.DeferredRegister;
import net.rmc.Bus;

/** 构造模组、按 NeoForge 的注册顺序把登记的内容取出来（design.md D7），触发启动阶段的事件（compat-bridge-2 design.md D4）。 */
public final class ModLoading {
    private ModLoading() {}

    /** 群系修改器类型的注册表（NeoForgeRegistries.Keys.BIOME_MODIFIER_SERIALIZERS）。 */
    private static final String BIOME_MODIFIERS = "neoforge:biome_modifier_serializers";

    /** NeoForge GameData.getRegistrationOrder() 里桥认得的几个，按它的先后（实体类型在物品前面：刷怪蛋构造时要取类型）。 */
    private static final List<String> ORDER =
            List.of("minecraft:sound_event", "minecraft:block", "minecraft:entity_type", "minecraft:item", "minecraft:block_entity_type",
                    "minecraft:menu", "minecraft:creative_mode_tab", BIOME_MODIFIERS);

    /** 正在构造的模组登记的 DeferredRegister；不在构造时是 null。 */
    private static List<DeferredRegister<?>> pending;

    /** 这条线程正在跑哪个模组的代码：登记到游戏总线的监听算它的。 */
    private static final ThreadLocal<String> CURRENT = new ThreadLocal<>();

    private static final Map<String, Commit> READY = new HashMap<>();
    private static final Map<String, Content> CONTENT = new HashMap<>();
    /** 装上的模组，按装的先后。 */
    private static final Map<String, ModContainer> MODS = new LinkedHashMap<>();

    /** 正在跑的模组的 id；不在模组代码里是 "?"。 */
    public static String current() {
        String mod = CURRENT.get();
        return mod == null ? "?" : mod;
    }

    /** 开始跑这个模组的代码，返回之前是哪个。 */
    public static String enter(String mod) {
        String before = CURRENT.get();
        CURRENT.set(mod);
        return before;
    }

    /** DeferredRegister.register(IEventBus) 调到这里。 */
    public static void add(DeferredRegister<?> r) {
        if (pending == null) {
            throw new IllegalStateException("只能在模组的构造函数里登记 DeferredRegister");
        }
        if (!pending.contains(r)) {
            pending.add(r);
        }
    }

    /**
     * 装一个模组，内容收集好、形状算好，还不碰引擎的注册表。
     *
     * @param classes 可能带 @Mod、@EventBusSubscriber 的类
     * @return 成功是 null，不然是错误的文字
     */
    static String load(String modId, String[] classes) {
        pending = new ArrayList<>();
        String before = enter(modId);
        String error = null;
        try {
            ClassLoader loader = ModLoading.class.getClassLoader();
            Bus bus = new Bus(modId);
            // 模组的静态初始化会按 id 找自己的容器、取总线（多加载器的注册辅助），所以构造之前就登记上
            ModContainer container = new FMLModContainer(modId, bus);
            ModList.get().rmcAdd(container);
            boolean any = false;
            for (String name : classes) {
                Mod m = find(name, loader, Mod.class);
                if (m != null && m.value().equals(modId)) {
                    construct(Class.forName(name, false, loader), container);
                    any = true;
                }
            }
            if (!any) {
                error = "没有 @Mod(\"" + modId + "\") 的类";
            } else {
                for (String name : classes) {
                    subscriber(name, loader, modId, bus);
                }
                Content content = collect(modId);
                READY.put(modId, Commit.prepare(modId, content));
                CONTENT.put(modId, content);
                MODS.put(modId, container);
            }
        } catch (java.lang.reflect.InvocationTargetException e) {
            error = Errors.text(e.getCause());
        } catch (Throwable t) {
            error = Errors.text(t);
        } finally {
            pending = null;
            enter(before);
        }
        if (error != null) {
            ((Bus) NeoForge.EVENT_BUS).forget(modId);
            Events.forget(modId);
            ModList.get().rmcRemove(modId);
        }
        return error;
    }

    private static <A extends java.lang.annotation.Annotation> A find(String name, ClassLoader loader, Class<A> annotation) throws ClassNotFoundException {
        return Class.forName(name, false, loader).getAnnotation(annotation);
    }

    /** 带 @EventBusSubscriber 的登记上；装不上的写一条错误，模组照常。 */
    private static void subscriber(String name, ClassLoader loader, String modId, Bus bus) {
        try {
            EventBusSubscriber s = find(name, loader, EventBusSubscriber.class);
            // 单机按客户端算
            if (s == null || !(s.modid().isEmpty() || s.modid().equals(modId)) || !List.of(s.value()).contains(Dist.CLIENT)) {
                return;
            }
            Bus.subscribe(Class.forName(name, true, loader), bus, (Bus) NeoForge.EVENT_BUS);
        } catch (Throwable t) {
            Native.log(2, "模组 " + modId + " 的监听类 " + name + " 装不上，跳过这个类：" + Errors.text(t));
        }
    }

    private static void construct(Class<?> c, ModContainer container) throws ReflectiveOperationException {
        Constructor<?>[] all = c.getConstructors();
        if (all.length != 1) {
            throw new IllegalStateException(c.getName() + " 要有且只有一个 public 构造函数");
        }
        Class<?>[] types = all[0].getParameterTypes();
        Object[] args = new Object[types.length];
        for (int i = 0; i < types.length; i++) {
            if (types[i] == IEventBus.class) {
                args[i] = container.getEventBus();
            } else if (types[i] == ModContainer.class) {
                args[i] = container;
            } else if (types[i] == Dist.class) {
                args[i] = Dist.CLIENT;
            } else {
                throw new IllegalStateException(c.getName() + " 的构造函数要 " + types[i].getName() + "，桥给不了");
            }
        }
        all[0].newInstance(args);
    }

    /** 收集到的内容：路径 → 对象，按登记的顺序。 */
    record Content(Map<String, Block> blocks, Map<String, Item> items, Map<String, BlockEntityType<?>> blockEntities, Map<String, MenuType<?>> menus,
            Map<String, CreativeModeTab> tabs, Map<String, EntityType<?>> entityTypes, Map<String, MapCodec<?>> biomeModifiers) {}

    private static Content collect(String modId) {
        Content out = new Content(new LinkedHashMap<>(), new LinkedHashMap<>(), new LinkedHashMap<>(), new LinkedHashMap<>(), new LinkedHashMap<>(),
                new LinkedHashMap<>(), new LinkedHashMap<>());
        for (DeferredRegister<?> r : pending) {
            if (!ORDER.contains(r.registryName())) {
                Native.log(1, "模组 " + modId + " 往 " + r.registryName() + " 注册内容，兼容桥还不支持，不注册");
            } else if (!r.namespace().equals(modId)) {
                throw new IllegalStateException("往别的命名空间 " + r.namespace() + " 注册，兼容桥还不支持");
            }
        }
        for (String registry : ORDER) {
            for (DeferredRegister<?> r : pending) {
                if (!r.registryName().equals(registry)) {
                    continue;
                }
                r.collect((path, value) -> {
                    switch (value) {
                        case Block b -> out.blocks.put(path, b);
                        case Item i -> out.items.put(path, i);
                        case BlockEntityType<?> t -> {
                            t.rmcName(Identifier.fromNamespaceAndPath(modId, path));
                            out.blockEntities.put(path, t);
                        }
                        case MenuType<?> t -> {
                            t.rmcName(Identifier.fromNamespaceAndPath(modId, path));
                            out.menus.put(path, t);
                        }
                        case CreativeModeTab t -> out.tabs.put(path, t);
                        // 生物在 commit 里注册到引擎（compat-bridge-4 design.md D2）；别的实体只在 Java 这边有（compat-bridge-3 design.md D7）
                        case EntityType<?> t -> out.entityTypes.put(path, t);
                        case MapCodec<?> c when registry.equals(BIOME_MODIFIERS) -> out.biomeModifiers.put(path, c);
                        // 声音事件：引擎按名字播，不用注册
                        default -> {}
                    }
                });
            }
        }
        return out;
    }

    /** 把收集好的内容和配置注册到引擎里。 */
    static void commit(String modId) {
        String before = enter(modId);
        try {
            ModContainer mod = MODS.get(modId);
            Content content = CONTENT.remove(modId);
            // 这几个事件 NeoForge 在注册表冻结以后才发；这里注册到引擎只有这一次机会，所以跟着本模组的内容一起做
            // （compat-bridge-4 design.md D2）。监听里抛异常的，那一个事件按没登记算。
            Map<EntityType<? extends LivingEntity>, AttributeSupplier> attributes = new HashMap<>();
            if (!content.entityTypes().isEmpty()) {
                fire(mod, new EntityAttributeCreationEvent(attributes));
            }
            READY.remove(modId).commit(() -> Mobs.commit(modId, content.entityTypes(), content.items(), attributes));
            content.biomeModifiers().forEach((path, codec) -> {
                @SuppressWarnings("unchecked")
                MapCodec<? extends BiomeModifier> modifier = (MapCodec<? extends BiomeModifier>) codec;
                BiomeModifiers.register(modId + ":" + path, modifier);
                Native.registerBiomeModifier(path);
            });
            BuildCreativeModeTabContentsEvent eggs = new BuildCreativeModeTabContentsEvent(CreativeModeTabs.SPAWN_EGGS);
            fire(mod, eggs);
            if (!eggs.rmcAccepted().isEmpty()) {
                Native.tabAccept("minecraft:spawn_eggs", eggs.rmcAccepted().stream().mapToInt(Ids::id).toArray());
            }
            RegisterSpawnPlacementsEvent placements = new RegisterSpawnPlacementsEvent();
            fire(mod, placements);
            Mobs.spawnPlacements(placements.rmcEntries());
            fire(mod, new EntityRenderersEvent.RegisterLayerDefinitions());
            fire(mod, new EntityRenderersEvent.RegisterRenderers());
            Renders.commit();
            for (ModConfig c : mod.rmcConfigs()) {
                if (c.getSpec() instanceof ModConfigSpec spec) {
                    spec.rmcReplay();
                    Native.configDone(c.getType().ordinal(), c.getFileName());
                } else {
                    Native.log(1, "模组 " + modId + " 的配置 " + c.getFileName() + " 不是 ModConfigSpec，引擎读不了");
                }
            }
        } finally {
            enter(before);
        }
    }

    /** 引擎读完配置文件了：取值，再触发启动阶段的事件，一个阶段全部模组做完再做下一个。 */
    static void lifecycle() {
        List<ModConfig> configs = MODS.values().stream()
                .flatMap(m -> m.rmcConfigs().stream())
                .filter(c -> c.getSpec() instanceof ModConfigSpec)
                .sorted(Comparator.comparing(ModConfig::getType))
                .toList();
        configs.forEach(c -> ((ModConfigSpec) c.getSpec()).rmcLoad());
        stage(m -> new RegisterCapabilitiesEvent());
        stage(m -> new RegisterPayloadHandlersEvent());
        stage(m -> new RegisterClientPayloadHandlersEvent());
        Payloads.done();
        for (ModConfig c : configs) {
            fire(MODS.get(c.getModId()), new ModConfigEvent.Loading(c));
        }
        stage(m -> new RegisterMenuScreensEvent(MenuScreens.rmcScreens()));
        parallel("FMLCommonSetupEvent", FMLCommonSetupEvent::new);
        parallel("FMLClientSetupEvent", FMLClientSetupEvent::new);
        parallel("FMLLoadCompleteEvent", FMLLoadCompleteEvent::new);
    }

    /** 能排任务的阶段：全部模组的监听跑完，再做排的任务（FML ModLoader.dispatchParallelEvent）。 */
    private static void parallel(String name, BiFunction<ModContainer, DeferredWorkQueue, Event> event) {
        DeferredWorkQueue work = new DeferredWorkQueue(name);
        stage(m -> event.apply(m, work));
        work.runTasks();
    }

    private static void stage(Function<ModContainer, Event> event) {
        MODS.values().forEach(m -> fire(m, event.apply(m)));
    }

    private static void fire(ModContainer m, Event event) {
        String before = enter(m.getModId());
        try {
            ((Bus) m.getEventBus()).fire(event, m.getModId(), null);
        } finally {
            enter(before);
        }
    }
}
