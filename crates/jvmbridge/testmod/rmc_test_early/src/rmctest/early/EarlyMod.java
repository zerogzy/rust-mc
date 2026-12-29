package rmctest.early;

import java.util.concurrent.CompletableFuture;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.event.lifecycle.FMLClientSetupEvent;
import net.neoforged.fml.event.lifecycle.FMLCommonSetupEvent;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/** 排在 rmc_test_events 前面的模组：启动阶段排的头一个任务抛异常（规格 compat-bridge-events「两个模组的任务」）。 */
@Mod("rmc_test_early")
public class EarlyMod {
    private static final Logger LOG = LogManager.getLogger("rmc_test_early");

    private static CompletableFuture<Void> broken;
    private static CompletableFuture<String> answer;

    public EarlyMod(IEventBus bus) {
        bus.addListener((FMLCommonSetupEvent e) -> {
            LOG.warn("@@ first setup");
            broken = e.enqueueWork(() -> {
                LOG.warn("@@ first task");
                throw new IllegalStateException("测试用的任务错误");
            });
            answer = e.enqueueWork(() -> "早");
            LOG.warn("@@ first queued " + broken.isDone() + " " + answer.isDone());
        });
        bus.addListener((FMLClientSetupEvent e) -> LOG.warn("@@ first client " + broken.isCompletedExceptionally() + " " + answer.join()));
    }
}
