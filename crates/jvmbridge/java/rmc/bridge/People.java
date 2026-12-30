package rmc.bridge;

import java.util.List;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Player;

/**
 * 在场的玩家，每人一份（openspec 变更 bridge-players）。引擎一次只办一个人的事，换到谁，{@link #current} 就是谁的对象。
 * 服务端和客户端各有各的对象，和原版一样；这里问的都是这条线程那一边的（{@link Side}）。
 */
public final class People {
    private People() {}

    /** 一个人，重生以后还是他。 */
    public static final class Person {
        /** 引擎给的编号；走了以后会给别人用。 */
        final int id;
        private final Side side;
        // 网络线程、另一边也看
        private volatile boolean gone;
        private volatile Player now;
        private Player previous;

        private Person(int id, Side side) {
            this.id = id;
            this.side = side;
        }

        boolean gone() {
            return this.gone;
        }

        /** 他现在的玩家对象，重生以后是新的。 */
        Player now() {
            return this.now;
        }

        /** 是不是客户端那一边的。 */
        public boolean client() {
            return this.side.client();
        }
    }

    /** 单人的那个人的编号，和引擎的 mob::PLAYER 一样。 */
    private static final int ALONE = -1;

    /** 正在造的玩家对象是谁的。 */
    private static final ThreadLocal<Person> MAKING = new ThreadLocal<>();

    /** 两边各先有单人的那个人。{@link Side} 装上时做：谁先碰到哪一个都已经有人。 */
    static void alone(Side side) {
        enter(side, ALONE);
    }

    /** 现在的玩家。 */
    public static Player current() {
        return Side.now().person.now;
    }

    /** 现在这个人的上一个玩家对象（PlayerEvent.Clone 的 getOriginal）。 */
    public static Player previous() {
        return Side.now().person.previous;
    }

    /** 造玩家对象时问：是谁的。 */
    public static Person person() {
        return MAKING.get();
    }

    /** 引擎里他的实体编号；作废的对象、走了的人是 {@link Entity#NO_TARGET}。 */
    public static int target(Player player) {
        Person p = player.rmcPerson();
        return p.gone || p.now != player ? Entity.NO_TARGET : p.id;
    }

    /** 在场的每个人现在的对象。 */
    public static List<Player> all() {
        return Side.now().people.values().stream().map(p -> p.now).toList();
    }

    /** 同一个进程里服务端那一边的他；没有（连着别人的服务器、走了）是 null。客户端问只有服务端说了算的事，哪条线程都能调。 */
    public static Player onServer(Player player) {
        Person p = Side.SERVER.people.get(player.rmcPerson().id);
        return p == null ? null : p.now;
    }

    private static Player make(Person p) {
        MAKING.set(p);
        try {
            return new ServerPlayer();
        } finally {
            MAKING.remove();
        }
    }

    private static void enter(Side side, int who) {
        Person p = side.people.get(who);
        if (p == null) {
            p = new Person(who, side);
            p.now = make(p);
            p.previous = p.now;
            side.people.put(who, p);
        }
        side.person = p;
    }

    // ---- 引擎调的，两边各说一遍 ----

    static void turn(int who) {
        Side side = Side.now();
        if (who != side.person.id) {
            side.menus.turn(side.person.id, who);
            enter(side, who);
        }
    }

    /** 走了：来不及好好关的菜单直接丢掉，坐着的下来。 */
    static void left(int who) {
        left(Side.now(), who);
    }

    private static void left(Side side, int who) {
        Person p = side.people.remove(who);
        if (p == null) {
            return;
        }
        p.gone = true;
        p.now.rmcLeave();
        side.menus.left(who, p == side.person);
        if (p == side.person) {
            // 他的编号可能马上给下一个人
            enter(side, who);
        }
    }

    /** 换一个新的玩家对象，旧的停在给的位置。 */
    static void replace(double x, double y, double z) {
        Person p = Side.now().person;
        p.previous = p.now;
        p.previous.rmcPark(x, y, z);
        p.now = make(p);
    }

    /** 换了世界：上一个世界的方块实体、菜单、实体都不要了，别的人也都走了。 */
    static void newWorld() {
        Side side = Side.now();
        for (Person p : List.copyOf(side.people.values())) {
            p.now.rmcLeave();
            if (p != side.person) {
                left(side, p.id);
            }
        }
        side.menus.clear();
        side.blockEntities.clear();
        if (!side.client()) {
            Entities.clear();
        }
    }
}
