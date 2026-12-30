package net.minecraft.world.damagesource;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.rmc.Extra;

/** 不带凶手的伤害来源，照 26.3 的同名类和 DamageTypes 里的 message id。引擎没有的种类按 generic 扣血（bridge-hooks 的 debt.md）。 */
public class DamageSources {
    private final DamageSource inFire = source("in_fire", "inFire");
    private final DamageSource campfire = source("campfire", "inFire");
    private final DamageSource lightningBolt = source("lightning_bolt", "lightningBolt");
    private final DamageSource onFire = source("on_fire", "onFire");
    private final DamageSource lava = source("lava", "lava");
    private final DamageSource hotFloor = source("hot_floor", "hotFloor");
    private final DamageSource inWall = source("in_wall", "inWall");
    private final DamageSource cramming = source("cramming", "cramming");
    private final DamageSource drown = source("drown", "drown");
    private final DamageSource starve = source("starve", "starve");
    private final DamageSource cactus = source("cactus", "cactus");
    private final DamageSource fall = source("fall", "fall");
    private final DamageSource flyIntoWall = source("fly_into_wall", "flyIntoWall");
    private final DamageSource fellOutOfWorld = source("out_of_world", "outOfWorld");
    private final DamageSource generic = source("generic", "generic");
    private final DamageSource magic = source("magic", "magic");
    private final DamageSource wither = source("wither", "wither");
    private final DamageSource dragonBreath = source("dragon_breath", "dragonBreath");
    private final DamageSource dryOut = source("dry_out", "dryout");
    private final DamageSource sweetBerryBush = source("sweet_berry_bush", "sweetBerryBush");
    private final DamageSource freeze = source("freeze", "freeze");
    private final DamageSource stalagmite = source("stalagmite", "stalagmite");
    private final DamageSource outsideBorder = source("outside_border", "outsideBorder");
    private final DamageSource genericKill = source("generic_kill", "genericKill");

    @Extra
    public DamageSources() {}

    private static DamageSource source(String name, String message) {
        return new DamageSource(new Holder.Reference<>(
                ResourceKey.create(Registries.DAMAGE_TYPE, Identifier.withDefaultNamespace(name)), new DamageType(message)));
    }

    /** 引擎给的死因名字 → 伤害来源，同一个名字是同一个对象。 */
    @Extra
    public static DamageSource rmcOf(String name) {
        return KNOWN.computeIfAbsent(name, n -> new DamageSource(Holder.direct(new DamageType(n))));
    }

    private static final Map<String, DamageSource> KNOWN = new ConcurrentHashMap<>();

    public DamageSource inFire() {
        return this.inFire;
    }

    public DamageSource campfire() {
        return this.campfire;
    }

    public DamageSource lightningBolt() {
        return this.lightningBolt;
    }

    public DamageSource onFire() {
        return this.onFire;
    }

    public DamageSource lava() {
        return this.lava;
    }

    public DamageSource hotFloor() {
        return this.hotFloor;
    }

    public DamageSource inWall() {
        return this.inWall;
    }

    public DamageSource cramming() {
        return this.cramming;
    }

    public DamageSource drown() {
        return this.drown;
    }

    public DamageSource starve() {
        return this.starve;
    }

    public DamageSource cactus() {
        return this.cactus;
    }

    public DamageSource fall() {
        return this.fall;
    }

    public DamageSource flyIntoWall() {
        return this.flyIntoWall;
    }

    public DamageSource fellOutOfWorld() {
        return this.fellOutOfWorld;
    }

    public DamageSource generic() {
        return this.generic;
    }

    public DamageSource magic() {
        return this.magic;
    }

    public DamageSource wither() {
        return this.wither;
    }

    public DamageSource dragonBreath() {
        return this.dragonBreath;
    }

    public DamageSource dryOut() {
        return this.dryOut;
    }

    public DamageSource sweetBerryBush() {
        return this.sweetBerryBush;
    }

    public DamageSource freeze() {
        return this.freeze;
    }

    public DamageSource stalagmite() {
        return this.stalagmite;
    }

    public DamageSource genericKill() {
        return this.genericKill;
    }

    public DamageSource outOfBorder() {
        return this.outsideBorder;
    }
}
