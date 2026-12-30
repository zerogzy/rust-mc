package net.minecraft.world.item.alchemy;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.rmc.Extra;

public class Potions {
    /** 同一种药水只有一个 Holder：原版的 is 比的是同一个。 */
    private static final Map<Identifier, Holder<Potion>> HOLDERS = new ConcurrentHashMap<>();

    public static final Holder<Potion> WATER = rmcHolder("minecraft:water");

    /** 引擎里药水的完整 id 换成 Holder。 */
    @Extra
    public static Holder<Potion> rmcHolder(String id) {
        return HOLDERS.computeIfAbsent(Identifier.parse(id), k -> new Holder.Reference<>(ResourceKey.create(Registries.POTION, k), new Potion(k.getPath())));
    }
}
