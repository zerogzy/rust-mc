package net.neoforged.neoforge.common.extensions;

import net.minecraft.core.Holder;
import net.minecraft.resources.ResourceKey;
import net.rmc.Extra;

/** NeoForge 加在 Holder 上的方法，只写了模组用到的 getKey。原版的 Holder 没有这个接口，所以标 Extra。 */
@Extra
public interface IHolderExtension<T> {
    /** 持有的东西的键，没有（直接持有的）是 null。 */
    @SuppressWarnings("unchecked")
    default ResourceKey<T> getKey() {
        return ((Holder<T>) this).unwrapKey().orElse(null);
    }
}
