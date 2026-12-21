package modelref;

import java.nio.file.Path;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.core.registries.Registries;
import net.minecraft.world.Difficulty;
import net.minecraft.world.level.GameRules;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.LevelSettings;
import net.minecraft.world.level.WorldDataConfiguration;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.presets.WorldPresets;
import net.neoforged.api.distmarker.Dist;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.loading.FMLEnvironment;
import net.neoforged.neoforge.client.event.ClientTickEvent;
import net.neoforged.neoforge.client.event.ScreenEvent;
import net.neoforged.neoforge.common.NeoForge;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * 原版取证 mod。只有带 -Dmodelref.run=<任务> 启动时才工作：
 * 标题画面出来后自己建一个超平坦创造世界 model_ref，进世界等 40 刻，跑导出，写到 -Dmodelref.out，然后退出游戏。
 */
@Mod("modelref")
public final class ModelRef {
    static final Logger LOG = LoggerFactory.getLogger("ModelRef");
    static final String RUN = System.getProperty("modelref.run", "");
    static final Path OUT = Path.of(System.getProperty("modelref.out", "modelref-out"));
    static final String WORLD = "model_ref";

    private static boolean worldRequested;
    private static int inWorldTicks;
    private static boolean done;

    public ModelRef() {
        if (RUN.isEmpty() || FMLEnvironment.dist != Dist.CLIENT) return;
        NeoForge.EVENT_BUS.addListener(ModelRef::onScreen);
        NeoForge.EVENT_BUS.addListener(ModelRef::onTick);
    }

    private static void onScreen(ScreenEvent.Init.Post e) {
        if (worldRequested || !(e.getScreen() instanceof TitleScreen)) return;
        worldRequested = true;
        Minecraft mc = Minecraft.getInstance();
        // 不抢用户的焦点：标题画面一出来就最小化（游戏照样跑、照样 tick）
        org.lwjgl.glfw.GLFW.glfwIconifyWindow(mc.getWindow().getWindow());
        LevelSettings ls = new LevelSettings(WORLD, GameType.CREATIVE, false, Difficulty.PEACEFUL, true, new GameRules(), WorldDataConfiguration.DEFAULT);
        mc.createWorldOpenFlows().createFreshLevel(WORLD, ls, new WorldOptions(1L, false, false),
            ra -> ra.registryOrThrow(Registries.WORLD_PRESET).getHolderOrThrow(WorldPresets.FLAT).value().createWorldDimensions(),
            new TitleScreen());
    }

    private static void onTick(ClientTickEvent.Post e) {
        Minecraft mc = Minecraft.getInstance();
        if (done || mc.level == null || mc.player == null) return;
        if (++inWorldTicks < 40) return;
        int code = 0;
        // 场景录制要跑很多刻：没跑完就下一刻再来
        if (RUN.equals("scenario")) {
            try {
                if (!ScenarioDump.tick(OUT)) return;
            } catch (Throwable t) {
                LOG.error("modelref: 场景录制失败", t);
                code = 1;
            }
        }
        done = true;
        try {
            switch (RUN) {
                case "scenario" -> {}
                case "winch" -> WinchDump.run(OUT);
                case "inventory" -> InventoryDump.run(OUT);
                case "ber" -> BerDump.run(OUT);
                case "entity" -> EntityItemDump.entities(OUT);
                case "item" -> EntityItemDump.items(OUT);
                case "ct" -> CtDump.run(OUT);
                case "place" -> PlaceDump.run(OUT);
                default -> throw new IllegalArgumentException("不认识的任务 " + RUN);
            }
            LOG.info("modelref: {} 导出完成 → {}", RUN, OUT.toAbsolutePath());
            if (code != 0) throw new IllegalStateException("场景录制失败");
        } catch (Throwable t) {
            LOG.error("modelref: 导出失败", t);
            code = 1;
        }
        try {
            java.nio.file.Files.writeString(OUT.resolve("_status.txt"), code == 0 ? "ok\n" : "failed\n");
        } catch (Exception ignored) {
        }
        mc.stop();
    }
}
