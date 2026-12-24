package net.minecraft.world.damagesource;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.rmc.Extra;

public class DamageSources {
    private final DamageSource cactus = source("cactus");
    private final DamageSource generic = source("generic");

    @Extra
    public DamageSources() {}

    private static DamageSource source(String name) {
        return new DamageSource(new Holder.Reference<>(
                ResourceKey.create(Registries.DAMAGE_TYPE, Identifier.withDefaultNamespace(name)), new DamageType(name)));
    }

    /** 引擎给的死因名字 → 伤害来源，同一个名字是同一个对象。 */
    @Extra
    public static DamageSource rmcOf(String name) {
        return KNOWN.computeIfAbsent(name, n -> new DamageSource(Holder.direct(new DamageType(n))));
    }

    private static final Map<String, DamageSource> KNOWN = new ConcurrentHashMap<>();

    public DamageSource cactus() {
        return this.cactus;
    }

    public DamageSource generic() {
        return this.generic;
    }
}
