package net.neoforged.fml;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Optional;
import net.rmc.Extra;

/**
 * FML 的同名类：装了哪些模组。只有模组用到的 get、isLoaded、getModContainerById；getMods、getModFiles、forEachModContainer 等没做。
 * 内容由 rmc.bridge.ModLoading 往里放：要在调模组的构造函数之前放进来（模组在构造函数里就会按 id 找自己的容器、取模组总线），
 * 装不上的再拿掉。
 */
public class ModList {
    private static final ModList INSTANCE = new ModList();

    private final Map<String, ModContainer> mods = new LinkedHashMap<>();

    private ModList() {}

    public static ModList get() {
        return INSTANCE;
    }

    public synchronized boolean isLoaded(String modTarget) {
        return this.mods.containsKey(modTarget);
    }

    public synchronized Optional<? extends ModContainer> getModContainerById(String modId) {
        return Optional.ofNullable(this.mods.get(modId));
    }

    /** 记下一个模组的容器（同一个 id 再放一次是替换）。 */
    @Extra
    public synchronized void rmcAdd(ModContainer container) {
        this.mods.put(container.getModId(), container);
    }

    /** 模组没装上，拿掉。 */
    @Extra
    public synchronized void rmcRemove(String modId) {
        this.mods.remove(modId);
    }
}
