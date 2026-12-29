package rmc.bridge;

import java.util.HashMap;
import java.util.Map;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Player;

/** 在场的玩家，每人一份（openspec 变更 bridge-players）。引擎一次只办一个人的事，换到谁，{@link #current} 就是谁的对象。 */
public final class People {
    private People() {}

    /** 一个人，重生以后还是他。 */
    public static final class Person {
        /** 引擎给的编号；走了以后会给别人用。 */
        final int id;
        // 网络线程也看
        private volatile boolean gone;
        private volatile Player now;
        private Player previous;

        private Person(int id) {
            this.id = id;
        }

        boolean gone() {
            return this.gone;
        }

        /** 他现在的玩家对象，重生以后是新的。 */
        Player now() {
            return this.now;
        }
    }

    /** 单人的那个人的编号，和引擎的 mob::PLAYER 一样。 */
    private static final int ALONE = -1;

    private static final Map<Integer, Person> ALL = new HashMap<>();
    /** 正在造的玩家对象是谁的。 */
    private static Person person;
    private static Player current;

    static {
        enter(ALONE);
    }

    /** 现在的玩家。 */
    public static Player current() {
        return current;
    }

    /** 现在这个人的上一个玩家对象（PlayerEvent.Clone 的 getOriginal）。 */
    public static Player previous() {
        return person.previous;
    }

    /** 造玩家对象时问：是谁的。 */
    public static Person person() {
        return person;
    }

    /** 引擎里他的实体编号；作废的对象、走了的人是 {@link Entity#NO_TARGET}。 */
    public static int target(Player player) {
        Person p = player.rmcPerson();
        return p.gone || p.now != player ? Entity.NO_TARGET : p.id;
    }

    /** 在场的每个人现在的对象。 */
    public static java.util.List<Player> all() {
        return ALL.values().stream().map(p -> p.now).toList();
    }

    private static void enter(int who) {
        Person p = ALL.get(who);
        if (p == null) {
            p = new Person(who);
            person = p;
            p.now = new ServerPlayer();
            p.previous = p.now;
            ALL.put(who, p);
        }
        person = p;
        current = p.now;
    }

    // ---- 引擎调的 ----

    static void turn(int who) {
        if (who != person.id) {
            Menus.turn(person.id, who);
            enter(who);
        }
    }

    /** 走了：来不及好好关的菜单直接丢掉，坐着的下来。 */
    static void left(int who) {
        Person p = ALL.remove(who);
        if (p == null) {
            return;
        }
        p.gone = true;
        p.now.rmcLeave();
        Menus.left(who, p == person);
        if (p == person) {
            // 他的编号可能马上给下一个人
            enter(who);
        }
    }

    /** 换一个新的玩家对象，旧的停在给的位置。 */
    static void replace(double x, double y, double z) {
        person.previous = person.now;
        person.previous.rmcPark(x, y, z);
        person.now = new ServerPlayer();
        current = person.now;
    }

    /** 换了世界：上一个世界的方块实体、菜单、实体都不要了，别的人也都走了。 */
    static void newWorld() {
        for (Person p : java.util.List.copyOf(ALL.values())) {
            p.now.rmcLeave();
            if (p != person) {
                left(p.id);
            }
        }
        Menus.clear();
        Entities.clear();
        BlockEntities.clear();
    }
}
