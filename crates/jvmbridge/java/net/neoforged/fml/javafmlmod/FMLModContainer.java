package net.neoforged.fml.javafmlmod;

import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.ModContainer;
import net.rmc.Extra;

/**
 * FML 的同名类：用 @Mod 类装起来的模组的容器（FML 里所有 Java 模组的容器都是它）。
 * 模组会写 {@code container instanceof FMLModContainer c ? c.getEventBus() : null}，所以桥给模组的容器要是这个类的对象。
 */
public class FMLModContainer extends ModContainer {
    /** FML 的构造函数收的是模组文件的信息，桥里只要 id 和模组总线。 */
    @Extra
    public FMLModContainer(String modId, IEventBus bus) {
        super(modId, bus);
    }

    @Override
    public IEventBus getEventBus() {
        return super.getEventBus();
    }
}
