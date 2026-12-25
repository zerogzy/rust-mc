package net.minecraft.world.entity.ai.attributes;

import net.minecraft.core.Holder;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.rmc.Extra;

/** 原版 26.3 的属性里模组常用的几个，名字和默认值照原版。引擎没有的（后六个）注册时写警告跳过。 */
public class Attributes {
    /** 注册表的键：桥里没有属性的注册表，自己建一个同名的键。要排在各属性前面：静态字段按写的先后初始化。 */
    @Extra
    public static final ResourceKey<net.minecraft.core.Registry<Attribute>> RMC_REGISTRY =
            ResourceKey.createRegistryKey(Identifier.withDefaultNamespace("attribute"));

    public static final Holder<Attribute> ARMOR = register("armor", 0.0);
    public static final Holder<Attribute> ARMOR_TOUGHNESS = register("armor_toughness", 0.0);
    public static final Holder<Attribute> ATTACK_DAMAGE = register("attack_damage", 2.0);
    public static final Holder<Attribute> FOLLOW_RANGE = register("follow_range", 32.0);
    public static final Holder<Attribute> KNOCKBACK_RESISTANCE = register("knockback_resistance", 0.0);
    public static final Holder<Attribute> MAX_HEALTH = register("max_health", 20.0);
    public static final Holder<Attribute> MOVEMENT_SPEED = register("movement_speed", 0.7);
    public static final Holder<Attribute> TEMPT_RANGE = register("tempt_range", 10.0);
    public static final Holder<Attribute> ATTACK_KNOCKBACK = register("attack_knockback", 0.0);
    public static final Holder<Attribute> ATTACK_SPEED = register("attack_speed", 4.0);
    public static final Holder<Attribute> FLYING_SPEED = register("flying_speed", 0.4);
    public static final Holder<Attribute> MAX_ABSORPTION = register("max_absorption", 0.0);
    public static final Holder<Attribute> SCALE = register("scale", 1.0);
    public static final Holder<Attribute> STEP_HEIGHT = register("step_height", 0.6);

    private static Holder<Attribute> register(String name, double defaultValue) {
        return new Holder.Reference<>(ResourceKey.create(RMC_REGISTRY, Identifier.withDefaultNamespace(name)),
                new Attribute("attribute.name." + name, defaultValue));
    }
}
