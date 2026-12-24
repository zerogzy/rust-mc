package net.minecraft.core.registries;

import net.minecraft.core.Registry;
import net.minecraft.sounds.SoundEvent;
import net.rmc.NamedRegistry;

public class BuiltInRegistries {
    public static final Registry<SoundEvent> SOUND_EVENT =
            new NamedRegistry<>(Registries.SOUND_EVENT, SoundEvent::createVariableRangeEvent, SoundEvent::location);
}
