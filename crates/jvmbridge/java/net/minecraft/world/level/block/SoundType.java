package net.minecraft.world.level.block;

import net.minecraft.resources.Identifier;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundEvents;

public class SoundType {
    public static final SoundType EMPTY =
            new SoundType(1.0F, 1.0F, SoundEvents.EMPTY, SoundEvents.EMPTY, SoundEvents.EMPTY, SoundEvents.EMPTY, SoundEvents.EMPTY);
    public static final SoundType WOOD = of("wood", 1.0F);
    public static final SoundType GRASS = of("grass", 1.0F);
    public static final SoundType STONE = of("stone", 1.0F);
    /** 金属的音调是 1.5。 */
    public static final SoundType METAL = of("metal", 1.5F);
    public static final SoundType GLASS = of("glass", 1.0F);
    public static final SoundType WOOL = of("wool", 1.0F);
    public static final SoundType BAMBOO = of("bamboo", 1.0F);
    public static final SoundType SCAFFOLDING = of("scaffolding", 1.0F);
    public static final SoundType SHROOMLIGHT = of("shroomlight", 1.0F);
    public static final SoundType CHAIN = of("chain", 1.0F);
    public static final SoundType COPPER = of("copper", 1.0F);
    public static final SoundType DEEPSLATE = of("deepslate", 1.0F);
    public static final SoundType HANGING_SIGN = of("hanging_sign", 1.0F);
    public static final SoundType NETHER_WOOD_HANGING_SIGN = of("nether_wood_hanging_sign", 1.0F);
    public static final SoundType BAMBOO_WOOD_HANGING_SIGN = of("bamboo_wood_hanging_sign", 1.0F);
    public static final SoundType BAMBOO_WOOD = of("bamboo_wood", 1.0F);
    public static final SoundType NETHER_WOOD = of("nether_wood", 1.0F);
    public static final SoundType CHERRY_WOOD = of("cherry_wood", 1.0F);
    public static final SoundType CHERRY_WOOD_HANGING_SIGN = of("cherry_wood_hanging_sign", 1.0F);
    public static final SoundType IRON = of("iron", 1.0F);

    public final float volume;
    public final float pitch;
    private final SoundEvent breakSound;
    private final SoundEvent stepSound;
    private final SoundEvent placeSound;
    private final SoundEvent hitSound;
    private final SoundEvent fallSound;

    public SoundType(
            float volume,
            float pitch,
            SoundEvent breakSound,
            SoundEvent stepSound,
            SoundEvent placeSound,
            SoundEvent hitSound,
            SoundEvent fallSound) {
        this.volume = volume;
        this.pitch = pitch;
        this.breakSound = breakSound;
        this.stepSound = stepSound;
        this.placeSound = placeSound;
        this.hitSound = hitSound;
        this.fallSound = fallSound;
    }

    private static SoundType of(String name, float pitch) {
        return new SoundType(
                1.0F, pitch, event(name, "break"), event(name, "step"), event(name, "place"), event(name, "hit"), event(name, "fall"));
    }

    private static SoundEvent event(String name, String what) {
        return SoundEvent.createVariableRangeEvent(Identifier.withDefaultNamespace("block." + name + "." + what));
    }

    public float getVolume() {
        return this.volume;
    }

    public float getPitch() {
        return this.pitch;
    }

    public SoundEvent getBreakSound() {
        return this.breakSound;
    }

    public SoundEvent getStepSound() {
        return this.stepSound;
    }

    public SoundEvent getPlaceSound() {
        return this.placeSound;
    }

    public SoundEvent getHitSound() {
        return this.hitSound;
    }

    public SoundEvent getFallSound() {
        return this.fallSound;
    }
}
