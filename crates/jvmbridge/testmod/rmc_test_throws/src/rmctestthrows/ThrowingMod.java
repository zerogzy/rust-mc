package rmctestthrows;

import net.minecraft.core.registries.Registries;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.registries.DeferredRegister;

/** 登记了一个方块以后在构造函数里出错：一样也不该注册。 */
@Mod("rmc_test_throws")
public class ThrowingMod {
    public ThrowingMod(IEventBus bus) {
        DeferredRegister<Block> blocks = DeferredRegister.create(Registries.BLOCK, "rmc_test_throws");
        blocks.register("never", key -> new Block(BlockBehaviour.Properties.of().setId(ResourceKey.create(Registries.BLOCK, key))));
        blocks.register(bus);
        throw new IllegalStateException("测试用的构造错误");
    }
}
