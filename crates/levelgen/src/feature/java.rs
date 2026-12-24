// `JavaSet` 照 JDK 25 java/util/HashMap.java 的行为写
//! 结果依赖 Java 运行库细节的几样东西：`HashSet` 的遍历次序、`Mth` 的正弦表。

use std::sync::LazyLock;

use structure::BlockPos;

/// 没有。
const NIL: usize = usize::MAX;

#[derive(Clone, Copy)]
struct Node {
    hash: u32,
    pos: BlockPos,
    next: usize,
    // 下面的只有变成红黑树的桶才用
    prev: usize,
    parent: usize,
    left: usize,
    right: usize,
    red: bool,
}

/// 遍历次序和 Java 的 `HashSet<BlockPos>` 相同的集合。
///
/// 按桶排，同一个桶里按链表。平铺一片的方块（苔藓、树冠）在小表里大量撞桶，一个桶到 9 个就变成红黑树，
/// 新元素插在树上的父节点后面，根还会挪到最前面，所以树也得照着来，不能只按放进来的先后。
///
/// 散列完全相同的两个位置在树里谁左谁右，Java 看对象的地址，每次运行都可能不同；这里一律往左。
#[derive(Clone, Default)]
pub(crate) struct JavaSet {
    nodes: Vec<Node>,
    /// 每个桶的第一个，和这个桶是不是树。
    table: Vec<(usize, bool)>,
    len: usize,
    /// 这之前的桶都是空的，取第一个时不用每次从头扫。
    first: usize,
}

fn hash(p: BlockPos) -> u32 {
    let h = p.y.wrapping_add(p.z.wrapping_mul(31)).wrapping_mul(31).wrapping_add(p.x) as u32;
    h ^ h >> 16
}

impl JavaSet {
    fn bucket(&self, hash: u32) -> usize {
        hash as usize & (self.table.len() - 1)
    }

    fn chain(&self, head: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors((head != NIL).then_some(head), |n| Some(self.nodes[*n].next).filter(|n| *n != NIL))
    }

    /// 已经在里面返回 `false`。
    pub fn insert(&mut self, pos: BlockPos) -> bool {
        if self.table.is_empty() {
            self.table = vec![(NIL, false); 16];
        }
        if self.contains(pos) {
            return false;
        }
        let hash = hash(pos);
        let i = self.bucket(hash);
        let x = self.nodes.len();
        self.nodes.push(Node { hash, pos, next: NIL, prev: NIL, parent: NIL, left: NIL, right: NIL, red: false });
        self.first = self.first.min(i);
        match self.table[i] {
            (NIL, _) => self.table[i] = (x, false),
            (head, true) => self.put_tree(head, x),
            (head, false) => {
                let (count, last) = self.chain(head).fold((0, NIL), |(count, _), n| (count + 1, n));
                self.nodes[last].next = x;
                if count >= 8 {
                    if self.table.len() < 64 { self.grow() } else { self.treeify_bucket(i) }
                }
            }
        }
        self.len += 1;
        if self.len > self.table.len() / 4 * 3 {
            self.grow();
        }
        true
    }

    /// `HashSet.addAll(HashSet)`。
    pub fn extend(&mut self, from: &JavaSet) {
        for p in from.iter() {
            self.insert(p);
        }
    }

    pub fn contains(&self, p: BlockPos) -> bool {
        !self.table.is_empty() && self.chain(self.table[self.bucket(hash(p))].0).any(|n| self.nodes[n].pos == p)
    }

    pub fn iter(&self) -> impl Iterator<Item = BlockPos> + '_ {
        self.table.iter().flat_map(|(head, _)| self.chain(*head)).map(|n| self.nodes[n].pos)
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// 取出遍历次序里的第一个（`iterator()` 的 `next()` 加 `remove()`）。
    pub fn pop_first(&mut self) -> Option<BlockPos> {
        if self.len == 0 {
            return None;
        }
        while self.table[self.first].0 == NIL {
            self.first += 1;
        }
        self.len -= 1;
        let (head, tree) = self.table[self.first];
        if tree {
            self.remove_tree_head(self.first);
        } else {
            self.table[self.first].0 = self.nodes[head].next;
        }
        Some(self.nodes[head].pos)
    }

    /// `resize`：容量翻倍，每个桶按先后分成低高两半。
    fn grow(&mut self) {
        let old = self.table.len();
        self.table.resize(old * 2, (NIL, false));
        for i in 0..old {
            let (head, tree) = self.table[i];
            let (low, high): (Vec<usize>, Vec<usize>) = self.chain(head).partition(|n| self.nodes[*n].hash as usize & old == 0);
            let whole = low.is_empty() || high.is_empty();
            for (bucket, part) in [(i, low), (i + old, high)] {
                let stays_tree = tree && part.len() > 6;
                self.table[bucket] = (part.first().copied().unwrap_or(NIL), stays_tree);
                for (k, &n) in part.iter().enumerate() {
                    self.nodes[n].next = part.get(k + 1).copied().unwrap_or(NIL);
                    self.nodes[n].prev = if k == 0 { NIL } else { part[k - 1] };
                }
                // 整个桶都分到一边时树原样留着
                if stays_tree && !whole {
                    self.treeify(bucket);
                }
            }
        }
        self.first = 0;
    }

    fn treeify_bucket(&mut self, i: usize) {
        let mut prev = NIL;
        for n in self.chain(self.table[i].0).collect::<Vec<_>>() {
            self.nodes[n].prev = prev;
            prev = n;
        }
        self.table[i].1 = true;
        self.treeify(i);
    }

    /// `TreeNode.treeify`。
    fn treeify(&mut self, i: usize) {
        let mut root = NIL;
        for x in self.chain(self.table[i].0).collect::<Vec<_>>() {
            self.nodes[x] = Node { parent: NIL, left: NIL, right: NIL, red: false, ..self.nodes[x] };
            root = if root == NIL {
                x
            } else {
                self.hang(root, x);
                self.balance_insertion(root, x)
            };
        }
        self.move_root_to_front(root);
    }

    /// 从 `root` 往下找到 `x` 的位置挂上去，返回父节点。
    fn hang(&mut self, root: usize, x: usize) -> usize {
        let mut p = root;
        loop {
            let left = self.nodes[x].hash <= self.nodes[p].hash;
            let next = if left { self.nodes[p].left } else { self.nodes[p].right };
            if next == NIL {
                *(if left { &mut self.nodes[p].left } else { &mut self.nodes[p].right }) = x;
                self.nodes[x].parent = p;
                return p;
            }
            p = next;
        }
    }

    fn root_of(&self, mut n: usize) -> usize {
        while self.nodes[n].parent != NIL {
            n = self.nodes[n].parent;
        }
        n
    }

    /// `putTreeVal`：在链表里插到父节点后面。
    fn put_tree(&mut self, head: usize, x: usize) {
        let root = self.root_of(head);
        let parent = self.hang(root, x);
        let after = self.nodes[parent].next;
        self.nodes[parent].next = x;
        self.nodes[x].prev = parent;
        self.nodes[x].next = after;
        if after != NIL {
            self.nodes[after].prev = x;
        }
        let root = self.balance_insertion(root, x);
        self.move_root_to_front(root);
    }

    fn move_root_to_front(&mut self, root: usize) {
        let i = self.bucket(self.nodes[root].hash);
        let first = self.table[i].0;
        if root == first {
            return;
        }
        self.table[i].0 = root;
        let Node { prev, next, .. } = self.nodes[root];
        if next != NIL {
            self.nodes[next].prev = prev;
        }
        if prev != NIL {
            self.nodes[prev].next = next;
        }
        if first != NIL {
            self.nodes[first].prev = root;
        }
        self.nodes[root].next = first;
        self.nodes[root].prev = NIL;
    }

    /// `parent` 下面原来是 `old` 的那一边换成 `new`；没有父节点时 `new` 就是根。
    fn replace_child(&mut self, parent: usize, old: usize, new: usize) {
        if self.nodes[parent].left == old {
            self.nodes[parent].left = new;
        } else {
            self.nodes[parent].right = new;
        }
    }

    fn child(&self, p: usize, left: bool) -> usize {
        if left { self.nodes[p].left } else { self.nodes[p].right }
    }

    fn set_child(&mut self, p: usize, left: bool, child: usize) {
        *(if left { &mut self.nodes[p].left } else { &mut self.nodes[p].right }) = child;
        if child != NIL {
            self.nodes[child].parent = p;
        }
    }

    fn is_red(&self, n: usize) -> bool {
        n != NIL && self.nodes[n].red
    }

    /// `rotateLeft`（`left` 为真）或 `rotateRight`，返回新的根。
    fn rotate(&mut self, root: usize, p: usize, left: bool) -> usize {
        if p == NIL {
            return root;
        }
        let r = self.child(p, !left);
        if r == NIL {
            return root;
        }
        self.set_child(p, !left, self.child(r, left));
        let parent = self.nodes[p].parent;
        self.nodes[r].parent = parent;
        if parent != NIL {
            self.replace_child(parent, p, r);
        }
        self.set_child(r, left, p);
        if parent == NIL {
            self.nodes[r].red = false;
            return r;
        }
        root
    }

    fn balance_insertion(&mut self, mut root: usize, mut x: usize) -> usize {
        self.nodes[x].red = true;
        loop {
            let mut parent = self.nodes[x].parent;
            if parent == NIL {
                self.nodes[x].red = false;
                return x;
            }
            let mut grand = self.nodes[parent].parent;
            if !self.nodes[parent].red || grand == NIL {
                return root;
            }
            let left = parent == self.nodes[grand].left;
            let uncle = self.child(grand, !left);
            if self.is_red(uncle) {
                self.nodes[uncle].red = false;
                self.nodes[parent].red = false;
                self.nodes[grand].red = true;
                x = grand;
                continue;
            }
            if x == self.child(parent, !left) {
                x = parent;
                root = self.rotate(root, x, left);
                parent = self.nodes[x].parent;
                grand = if parent == NIL { NIL } else { self.nodes[parent].parent };
            }
            if parent != NIL {
                self.nodes[parent].red = false;
                if grand != NIL {
                    self.nodes[grand].red = true;
                    root = self.rotate(root, grand, !left);
                }
            }
        }
    }

    /// 迭代器删掉树桶里排在最前面的那个（`removeTreeNode(…, movable = false)`）：根不挪位置，树也不拆回链表。
    fn remove_tree_head(&mut self, i: usize) {
        let p = self.table[i].0;
        let first = self.nodes[p].next;
        self.table[i].0 = first;
        if first == NIL {
            self.table[i].1 = false;
            return;
        }
        self.nodes[first].prev = NIL;
        let mut root = self.root_of(p);
        let Node { left, right, .. } = self.nodes[p];
        let replacement = if left != NIL && right != NIL {
            // 和后继换位置，颜色也换
            let mut s = right;
            while self.nodes[s].left != NIL {
                s = self.nodes[s].left;
            }
            (self.nodes[s].red, self.nodes[p].red) = (self.nodes[p].red, self.nodes[s].red);
            let after = self.nodes[s].right;
            let parent = self.nodes[p].parent;
            if s == right {
                self.nodes[p].parent = s;
                self.nodes[s].right = p;
            } else {
                let above = self.nodes[s].parent;
                self.nodes[p].parent = above;
                self.replace_child(above, s, p);
                self.set_child(s, false, right);
            }
            self.nodes[p].left = NIL;
            self.set_child(p, false, after);
            self.set_child(s, true, left);
            self.nodes[s].parent = parent;
            if parent == NIL {
                root = s;
            } else {
                self.replace_child(parent, p, s);
            }
            if after != NIL { after } else { p }
        } else if left != NIL {
            left
        } else if right != NIL {
            right
        } else {
            p
        };
        if replacement != p {
            let parent = self.nodes[p].parent;
            self.nodes[replacement].parent = parent;
            if parent == NIL {
                root = replacement;
                self.nodes[root].red = false;
            } else {
                self.replace_child(parent, p, replacement);
            }
        }
        if !self.nodes[p].red {
            self.balance_deletion(root, replacement);
        }
        if replacement == p {
            let parent = self.nodes[p].parent;
            if parent != NIL {
                self.replace_child(parent, p, NIL);
            }
        }
    }

    fn balance_deletion(&mut self, mut root: usize, mut x: usize) {
        loop {
            if x == NIL || x == root {
                return;
            }
            let mut parent = self.nodes[x].parent;
            if parent == NIL || self.nodes[x].red {
                self.nodes[x].red = false;
                return;
            }
            let left = self.nodes[parent].left == x;
            let mut sibling = self.child(parent, !left);
            if self.is_red(sibling) {
                self.nodes[sibling].red = false;
                self.nodes[parent].red = true;
                root = self.rotate(root, parent, left);
                parent = self.nodes[x].parent;
                sibling = if parent == NIL { NIL } else { self.child(parent, !left) };
            }
            if sibling == NIL {
                x = parent;
                continue;
            }
            let (near, far) = (self.child(sibling, left), self.child(sibling, !left));
            if !self.is_red(near) && !self.is_red(far) {
                self.nodes[sibling].red = true;
                x = parent;
                continue;
            }
            if !self.is_red(far) {
                self.nodes[near].red = false;
                self.nodes[sibling].red = true;
                root = self.rotate(root, sibling, !left);
                parent = self.nodes[x].parent;
                sibling = if parent == NIL { NIL } else { self.child(parent, !left) };
            }
            if sibling != NIL {
                self.nodes[sibling].red = parent != NIL && self.nodes[parent].red;
                let far = self.child(sibling, !left);
                if far != NIL {
                    self.nodes[far].red = false;
                }
            }
            if parent != NIL {
                self.nodes[parent].red = false;
                root = self.rotate(root, parent, left);
            }
            x = root;
        }
    }
}

static SIN: LazyLock<Vec<f32>> = LazyLock::new(|| (0..65536).map(|i| libm::sin(i as f64 / 10430.378350470453) as f32).collect());

/// `Mth.sin`。
pub(crate) fn sin(v: f64) -> f32 {
    SIN[((v * 10430.378350470453) as i64 & 65535) as usize]
}

/// `Mth.cos`。
pub(crate) fn cos(v: f64) -> f32 {
    SIN[((v * 10430.378350470453 + 16384.0) as i64 & 65535) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 对照 Java 的真实次序，格式见 tests/data/features/README.md 的 sets.txt。
    #[test]
    fn set_matches_java() {
        let text = include_str!("../../tests/data/features/sets.txt");
        let mut trees = 0;
        for line in text.lines() {
            let words: Vec<&str> = line.split(' ').collect();
            let n: Vec<i32> = words[1..7].iter().map(|w| w.parse().unwrap()).collect();
            let mut set = JavaSet::default();
            for x in -n[3]..=n[3] {
                for z in -n[3]..=n[3] {
                    for y in 0..n[4] {
                        assert!(set.insert(BlockPos::new(n[0] + x + z * n[5], n[1] + y, n[2] + z)));
                    }
                }
            }
            trees += set.table.iter().filter(|(_, tree)| *tree).count();
            let mut order = Vec::new();
            if words[0] == "list" {
                order.extend(set.iter());
                assert!(!set.insert(order[0]));
            } else {
                while let Some(p) = set.pop_first() {
                    order.push(p);
                    let i = order.len() as i32;
                    if i % 2 == 0 && i < 400 {
                        set.insert(BlockPos::new(p.x + 3, p.y + i % 3 - 1, p.z + 2));
                    }
                }
                assert!(set.is_empty());
            }
            let order: Vec<String> = order.iter().map(|p| format!("{},{},{}", p.x, p.y, p.z)).collect();
            assert_eq!(order, words[7..], "{}", words[..7].join(" "));
        }
        assert!(trees > 10, "对照数据里要有变成树的桶，只有 {trees} 个");
    }

    #[test]
    fn trigonometry_table() {
        assert_eq!((sin(0.0), cos(0.0)), (0.0, 1.0));
        assert_eq!(sin(std::f64::consts::FRAC_PI_2), 1.0);
        assert!(cos(std::f64::consts::FRAC_PI_2).abs() < 1e-4);
    }
}
