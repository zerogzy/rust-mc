package net.neoforged.neoforge.capabilities;

import java.util.Objects;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.neoforged.bus.api.Event;
import net.neoforged.fml.event.IModBusEvent;
import net.rmc.Extra;
import rmc.bridge.BlockEntities;

public class RegisterCapabilitiesEvent extends Event implements IModBusEvent {
    @Extra
    public RegisterCapabilitiesEvent() {}

    /** 是 Container 的收下不用：漏斗直接存取它的格子。别的不登记，写一条警告。 */
    public <T, C, BE extends BlockEntity> void registerBlockEntity(
            BlockCapability<T, C> capability, BlockEntityType<BE> blockEntityType, ICapabilityProvider<? super BE, C, T> provider) {
        Objects.requireNonNull(provider);
        BlockEntities.capability(capability.name(), blockEntityType);
    }
}
