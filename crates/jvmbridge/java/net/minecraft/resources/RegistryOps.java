package net.minecraft.resources;

import com.mojang.serialization.DynamicOps;
import net.minecraft.core.HolderLookup;

/**
 * 原版的同名类：带着注册表的 DynamicOps。桥的 Codec 不经过 DynamicOps，这里只当记号用
 * （模组的数据生成代码会 create 一个再交给 encodeStart，那一步抛 UnsupportedOperationException）。
 */
public class RegistryOps<T> implements DynamicOps<T> {
    private final DynamicOps<T> parent;
    private final HolderLookup.Provider lookupProvider;

    private RegistryOps(DynamicOps<T> parent, HolderLookup.Provider lookupProvider) {
        this.parent = parent;
        this.lookupProvider = lookupProvider;
    }

    public static <T> RegistryOps<T> create(DynamicOps<T> parent, HolderLookup.Provider lookupProvider) {
        return new RegistryOps<>(parent, lookupProvider);
    }
}
