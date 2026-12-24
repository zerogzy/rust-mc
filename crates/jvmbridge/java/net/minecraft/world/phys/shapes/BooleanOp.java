package net.minecraft.world.phys.shapes;

/** 两个形状怎么合：参数是这一格在不在第一个、第二个形状里。 */
public interface BooleanOp {
    BooleanOp FALSE = (first, second) -> false;
    BooleanOp ONLY_SECOND = (first, second) -> second && !first;
    BooleanOp ONLY_FIRST = (first, second) -> first && !second;
    BooleanOp NOT_SAME = (first, second) -> first != second;
    BooleanOp AND = (first, second) -> first && second;
    BooleanOp FIRST = (first, second) -> first;
    BooleanOp SECOND = (first, second) -> second;
    BooleanOp OR = (first, second) -> first || second;

    boolean apply(boolean first, boolean second);
}
