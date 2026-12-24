package net.minecraft.sounds;

import java.util.Optional;
import net.minecraft.resources.Identifier;

public record SoundEvent(Identifier location, Optional<Float> fixedRange) {
    public static SoundEvent createVariableRangeEvent(Identifier location) {
        return new SoundEvent(location, Optional.empty());
    }

    public static SoundEvent createFixedRangeEvent(Identifier location, float range) {
        return new SoundEvent(location, Optional.of(range));
    }

    /** 音量大于 1 时传得更远，1 是 16 格。 */
    public float getRange(float volume) {
        return this.fixedRange.orElse(volume > 1.0F ? 16.0F * volume : 16.0F);
    }
}
