package net.neoforged.fml;

import java.util.ArrayList;
import java.util.List;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.config.IConfigSpec;
import net.neoforged.fml.config.ModConfig;
import net.neoforged.neoforge.common.ModConfigSpec;
import net.rmc.Extra;
import rmc.bridge.Native;

/** NeoForge 里是抽象类，桥里每个模组一个，由 rmc.bridge 建。 */
public class ModContainer {
    protected final String modId;
    private final IEventBus bus;
    private final List<ModConfig> configs = new ArrayList<>();

    @Extra
    public ModContainer(String modId, IEventBus bus) {
        this.modId = modId;
        this.bus = bus;
    }

    public final String getModId() {
        return this.modId;
    }

    public final String getNamespace() {
        return this.modId;
    }

    public IEventBus getEventBus() {
        return this.bus;
    }

    public void registerConfig(ModConfig.Type type, IConfigSpec configSpec) {
        // 空的不登记，照原件
        if (!configSpec.isEmpty()) {
            this.registerConfig(type, configSpec, this.modId + "-" + type.extension() + ".toml");
        }
    }

    public void registerConfig(ModConfig.Type type, IConfigSpec configSpec, String fileName) {
        if (type == ModConfig.Type.STARTUP) {
            // 原件在这里就读文件；引擎没有这一类
            Native.log(1, "模组 " + this.modId + " 的 STARTUP 配置 " + fileName + " 引擎还不支持，一直用默认值");
            if (configSpec instanceof ModConfigSpec s) {
                s.rmcDefaults();
            }
            return;
        }
        this.configs.add(new ModConfig(type, configSpec, this.modId, fileName));
    }

    /** 登记过的配置，按登记的先后。 */
    @Extra
    public List<ModConfig> rmcConfigs() {
        return this.configs;
    }
}
