package rmc.bridge;

import java.lang.management.ManagementFactory;
import java.util.ArrayList;
import java.util.List;

/** JVM 实际用的参数，给测试和内存统计看。 */
final class Info {
    private Info() {}

    /** [堆上限字节数, 垃圾回收器的名字（逗号隔开）, 启动参数…]。 */
    static String[] vm() {
        List<String> out = new ArrayList<>();
        out.add(Long.toString(Runtime.getRuntime().maxMemory()));
        List<String> gc = new ArrayList<>();
        ManagementFactory.getGarbageCollectorMXBeans().forEach(b -> gc.add(b.getName()));
        out.add(String.join(",", gc));
        out.addAll(ManagementFactory.getRuntimeMXBean().getInputArguments());
        return out.toArray(new String[0]);
    }
}
