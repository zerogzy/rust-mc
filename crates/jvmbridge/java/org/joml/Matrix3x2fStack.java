package org.joml;

import java.util.ArrayDeque;
import java.util.Deque;
import net.rmc.Todo;

/** 只有平移：引擎的界面画法还不能转、不能缩放。 */
public class Matrix3x2fStack {
    private final Deque<float[]> saved = new ArrayDeque<>();
    private float x;
    private float y;

    public Matrix3x2fStack(int stackSize) {}

    public Matrix3x2fStack pushMatrix() {
        this.saved.push(new float[] {this.x, this.y});
        return this;
    }

    public Matrix3x2fStack popMatrix() {
        if (this.saved.isEmpty()) {
            throw new IllegalStateException("already at the bottom of the stack");
        }
        float[] old = this.saved.pop();
        this.x = old[0];
        this.y = old[1];
        return this;
    }

    public Matrix3x2fStack translate(float x, float y) {
        this.x += x;
        this.y += y;
        return this;
    }

    public Matrix3x2fStack scale(float x, float y) {
        Todo.once("界面画法的缩放（pose().scale）");
        return this;
    }

    public Matrix3x2fStack rotate(float ang) {
        Todo.once("界面画法的旋转（pose().rotate）");
        return this;
    }

    /** 平移到了哪里，取整。 */
    public int rmcX() {
        return Math.round(this.x);
    }

    public int rmcY() {
        return Math.round(this.y);
    }
}
