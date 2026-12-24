package rmc.bridge;

import java.lang.reflect.Constructor;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.block.Block;
import net.neoforged.api.distmarker.Dist;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.ModContainer;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.registries.DeferredRegister;
import net.rmc.QuietBus;

/** 构造模组、按 NeoForge 的注册顺序把登记的内容取出来（design.md D7）。 */
public final class ModLoading {
    private ModLoading() {}

    /** NeoForge GameData.getRegistrationOrder() 里桥认得的几个，按它的先后。 */
    private static final List<String> ORDER =
            List.of("minecraft:sound_event", "minecraft:block", "minecraft:item", "minecraft:creative_mode_tab");

    /** 正在构造的模组登记的 DeferredRegister；不在构造时是 null。 */
    private static List<DeferredRegister<?>> pending;

    private static final Map<String, Commit> READY = new HashMap<>();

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
     * @param classes 可能带 @Mod 的类
     * @return 成功是 null，不然是错误的文字
     */
    static String load(String modId, String[] classes) {
        pending = new ArrayList<>();
        try {
            ClassLoader loader = ModLoading.class.getClassLoader();
            boolean any = false;
            for (String name : classes) {
                Class<?> c = Class.forName(name, false, loader);
                Mod m = c.getAnnotation(Mod.class);
                if (m != null && m.value().equals(modId)) {
                    construct(c, modId);
                    any = true;
                }
            }
            if (!any) {
                return "没有 @Mod(\"" + modId + "\") 的类";
            }
            READY.put(modId, Commit.prepare(modId, collect(modId)));
            return null;
        } catch (java.lang.reflect.InvocationTargetException e) {
            return Errors.text(e.getCause());
        } catch (Throwable t) {
            return Errors.text(t);
        } finally {
            pending = null;
        }
    }

    private static void construct(Class<?> c, String modId) throws ReflectiveOperationException {
        Constructor<?>[] all = c.getConstructors();
        if (all.length != 1) {
            throw new IllegalStateException(c.getName() + " 要有且只有一个 public 构造函数");
        }
        IEventBus bus = new QuietBus();
        Class<?>[] types = all[0].getParameterTypes();
        Object[] args = new Object[types.length];
        for (int i = 0; i < types.length; i++) {
            if (types[i] == IEventBus.class) {
                args[i] = bus;
            } else if (types[i] == ModContainer.class) {
                args[i] = new ModContainer(modId, bus);
            } else if (types[i] == Dist.class) {
                args[i] = Dist.CLIENT;
            } else {
                throw new IllegalStateException(c.getName() + " 的构造函数要 " + types[i].getName() + "，桥给不了");
            }
        }
        all[0].newInstance(args);
    }

    /** 收集到的内容：路径 → 对象，按登记的顺序。 */
    record Content(Map<String, Block> blocks, Map<String, Item> items, Map<String, CreativeModeTab> tabs) {}

    private static Content collect(String modId) {
        Content out = new Content(new LinkedHashMap<>(), new LinkedHashMap<>(), new LinkedHashMap<>());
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
                        case CreativeModeTab t -> out.tabs.put(path, t);
                        // 声音事件：引擎按名字播，不用注册
                        default -> {}
                    }
                });
            }
        }
        return out;
    }

    /** 把收集好的内容注册到引擎里。 */
    static void commit(String modId) {
        READY.remove(modId).commit();
    }
}
