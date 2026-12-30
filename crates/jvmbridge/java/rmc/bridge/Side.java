package rmc.bridge;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * 说「现在」的那些：现在办的是谁、他开着的菜单、这次回调碰过的方块实体。服务端和客户端的线程同时在 Java 里，各有一份
 * （openspec 变更 bridge-threading，design.md D9）。只有这一边的线程改；别的线程只看 {@link #people}。
 */
final class Side {
    static final Side SERVER = new Side();
    static final Side CLIENT = new Side();

    /** 在场的人，按引擎给的编号。 */
    final Map<Integer, People.Person> people = new ConcurrentHashMap<>();
    volatile People.Person person;
    final Menus menus = new Menus(this);
    final BlockEntities blockEntities = new BlockEntities(this);
    /** 在玩家的右键里：只有这时能开菜单。 */
    boolean using;
    /** 客户端正拿着两边共用的东西（画一只生物、给它造副本）：服务端可能在等它，这时不能反过来等服务端，见 {@link Far#away}。 */
    boolean sharing;

    static {
        People.alone(SERVER);
        People.alone(CLIENT);
    }

    private Side() {}

    /** 这条线程的。客户端那条是客户端的，别的（走刻的、模组自己的）都算服务端的；两边在同一条线程上时只用服务端的。 */
    static Side now() {
        return Thread.currentThread() == Threads.client() ? CLIENT : SERVER;
    }

    boolean client() {
        return this == CLIENT;
    }
}
