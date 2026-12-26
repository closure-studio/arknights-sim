//! TDynamicTree (cs 1088500), the b2DynamicTree of Box2D 2.4: boxes a little larger than what they hold, in a tree
//! that is balanced as they come and go. The order in which a query finds them follows from how it has grown.
use crate::math::{EPS, Vec2};

/// A TAABB in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Aabb {
    lower: Vec2,
    upper: Vec2,
}

impl Aabb {
    /// GetSquareAABB, of half the side `reach`.
    pub fn around((x, y): Vec2, reach: f32) -> Self {
        Self {
            lower: (x - reach, y - reach),
            upper: (x + reach, y + reach),
        }
    }
    fn grown(self, by: f32) -> Self {
        Self {
            lower: (self.lower.0 - by, self.lower.1 - by),
            upper: (self.upper.0 + by, self.upper.1 + by),
        }
    }
    /// Combine 2C4361C.
    fn with(self, other: Self) -> Self {
        Self {
            lower: (
                self.lower.0.min(other.lower.0),
                self.lower.1.min(other.lower.1),
            ),
            upper: (
                self.upper.0.max(other.upper.0),
                self.upper.1.max(other.upper.1),
            ),
        }
    }
    /// GetPerimeter 2C43564.
    fn perimeter(self) -> f32 {
        let sum = (self.upper.0 - self.lower.0) + (self.upper.1 - self.lower.1);
        sum + sum
    }
    /// Contains 2C436E4.
    fn contains(self, other: Self) -> bool {
        self.lower.0 <= other.lower.0
            && self.lower.1 <= other.lower.1
            && other.upper.0 <= self.upper.0
            && other.upper.1 <= self.upper.1
    }
    pub fn overlaps(self, other: Self) -> bool {
        self.lower.0 <= other.upper.0
            && self.lower.1 <= other.upper.1
            && other.lower.0 <= self.upper.0
            && other.lower.1 <= self.upper.1
    }
    /// TestOverlap 2C439A0 with a circle.
    pub fn touches(self, (x, y): Vec2, radius: f32) -> bool {
        let near = |v: f32, low: f32, high: f32| v.max(low).min(high);
        let dx = x - near(x, self.lower.0, self.upper.0);
        let dy = y - near(y, self.lower.1, self.upper.1);
        dx * dx + dy * dy < radius * radius + EPS
    }
}

#[derive(Clone)]
struct Node<T> {
    parent: Option<usize>,
    children: Option<[usize; 2]>,
    height: i32,
    aabb: Aabb,
    /// What a leaf holds.
    value: Option<T>,
}

#[derive(Clone)]
pub(crate) struct Tree<T> {
    nodes: Vec<Node<T>>,
    free: Vec<usize>,
    root: Option<usize>,
}

impl<T> Default for Tree<T> {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            free: Vec::new(),
            root: None,
        }
    }
}

/// How far a box can move before its leaf does.
const MARGIN: f32 = 0.1;

impl<T: Copy + PartialEq> Tree<T> {
    fn leaf(&self, value: T) -> Option<usize> {
        self.nodes.iter().position(|node| node.value == Some(value))
    }
    fn allocate(&mut self, aabb: Aabb, value: Option<T>) -> usize {
        let node = Node {
            parent: None,
            children: None,
            height: 0,
            aabb,
            value,
        };
        if let Some(index) = self.free.pop() {
            self.nodes[index] = node;
            index
        } else {
            self.nodes.push(node);
            self.nodes.len() - 1
        }
    }
    fn release(&mut self, index: usize) {
        self.nodes[index].value = None;
        self.free.push(index);
    }

    /// CreateProxy.
    pub fn add(&mut self, value: T, aabb: Aabb) {
        let leaf = self.allocate(aabb.grown(MARGIN), Some(value));
        self.insert(leaf);
    }
    /// DestroyProxy.
    pub fn remove(&mut self, value: T) {
        if let Some(leaf) = self.leaf(value) {
            self.take_out(leaf);
            self.release(leaf);
        }
    }
    /// MoveProxy 8412CB4. Nobody who calls it says how fast it moves (273C468).
    pub fn shift(&mut self, value: T, aabb: Aabb) {
        let Some(leaf) = self.leaf(value) else {
            return;
        };
        let (old, fat) = (self.nodes[leaf].aabb, aabb.grown(MARGIN));
        if old.contains(aabb) && fat.grown(4. * MARGIN).contains(old) {
            return;
        }
        self.take_out(leaf);
        self.nodes[leaf].aabb = fat;
        self.insert(leaf);
    }

    /// InsertLeaf 8414440.
    fn insert(&mut self, leaf: usize) {
        let Some(mut index) = self.root else {
            self.root = Some(leaf);
            self.nodes[leaf].parent = None;
            return;
        };
        let own = self.nodes[leaf].aabb;
        while let Some(children) = self.nodes[index].children {
            let combined = self.nodes[index].aabb.with(own).perimeter();
            let area = self.nodes[index].aabb.perimeter();
            let inherited = combined - area;
            let inherited = inherited + inherited;
            let cost = combined + combined;
            let [first, second] = children.map(|child| {
                let child = &self.nodes[child];
                let area = own.with(child.aabb).perimeter();
                let grows = match child.children {
                    None => area,
                    Some(_) => area - child.aabb.perimeter(),
                };
                inherited + grows
            });
            if cost < first && cost < second {
                break;
            }
            index = children[usize::from(first >= second)];
        }
        let sibling = index;
        let above = self.nodes[sibling].parent;
        let parent = self.allocate(own.with(self.nodes[sibling].aabb), None);
        self.nodes[parent].height = self.nodes[sibling].height + 1;
        self.nodes[parent].children = Some([sibling, leaf]);
        self.replace(above, sibling, parent);
        self.nodes[sibling].parent = Some(parent);
        self.nodes[leaf].parent = Some(parent);
        self.adjust(Some(parent));
    }
    /// The child `old` of `parent`, or the root, is `new` now.
    fn replace(&mut self, parent: Option<usize>, old: usize, new: usize) {
        self.nodes[new].parent = parent;
        let Some(parent) = parent else {
            self.root = Some(new);
            return;
        };
        let children = self.nodes[parent].children.as_mut();
        for child in children.expect("a parent has children") {
            if *child == old {
                *child = new;
            }
        }
    }
    /// RemoveLeaf 8414C88.
    fn take_out(&mut self, leaf: usize) {
        let Some(parent) = self.nodes[leaf].parent else {
            self.root = None;
            return;
        };
        let children = self.nodes[parent].children.expect("a parent has children");
        let sibling = children[usize::from(children[0] == leaf)];
        let above = self.nodes[parent].parent;
        self.replace(above, parent, sibling);
        self.release(parent);
        self.adjust(above);
    }
    /// From here up to the root.
    fn adjust(&mut self, mut index: Option<usize>) {
        while let Some(at) = index {
            let at = self.balance(at);
            self.measure(at);
            index = self.nodes[at].parent;
        }
    }
    fn measure(&mut self, index: usize) {
        let children = self.nodes[index].children.expect("a parent has children");
        let [a, b] = children.map(|child| (self.nodes[child].aabb, self.nodes[child].height));
        self.nodes[index].aabb = a.0.with(b.0);
        self.nodes[index].height = 1 + a.1.max(b.1);
    }
    /// Balance 8414FB0: a child that is higher than the other by two takes the place of `a`, which gets the lower
    /// one of its children.
    fn balance(&mut self, a: usize) -> usize {
        let node = &self.nodes[a];
        let Some(children) = node.children.filter(|_| node.height >= 2) else {
            return a;
        };
        let height = |index: usize| self.nodes[index].height;
        let lean = height(children[1]) - height(children[0]);
        if lean.abs() < 2 {
            return a;
        }
        let side = usize::from(lean > 0);
        let up = children[side];
        let own = self.nodes[up].children.expect("the higher child has some");
        let first = height(own[0]) > height(own[1]);
        let (kept, given) = if first {
            (own[0], own[1])
        } else {
            (own[1], own[0])
        };
        let above = self.nodes[a].parent;
        self.replace(above, a, up);
        self.nodes[a].parent = Some(up);
        self.nodes[up].children = Some([a, kept]);
        let children = self.nodes[a].children.as_mut();
        children.expect("it has two")[side] = given;
        self.nodes[given].parent = Some(a);
        self.measure(a);
        self.measure(up);
        up
    }

    /// QueryEntity 8413C24: what lies in a leaf that `meets`. The second child comes first (8413CD4-D00).
    pub fn query(&self, meets: impl Fn(Aabb) -> bool) -> Vec<T> {
        let mut found = Vec::new();
        let mut stack: Vec<_> = self.root.into_iter().collect();
        while let Some(index) = stack.pop() {
            let node = &self.nodes[index];
            if !meets(node.aabb) {
                continue;
            }
            stack.extend(node.children.into_iter().flatten());
            found.extend(node.value);
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn box_at(x: f32) -> Aabb {
        Aabb::around((x, 0.), 0.5)
    }

    /// The sibling is the first child and the new leaf the second, and a query looks at the second one first.
    #[test]
    fn a_query_finds_the_leaves_from_the_last_child() {
        let mut tree = Tree::default();
        for (value, x) in [(1, 0.), (2, 10.), (3, 0.2), (4, 10.2)] {
            tree.add(value, box_at(x));
        }
        assert_eq!(tree.query(|_| true), [4, 2, 3, 1]);
        assert_eq!(tree.query(|own| own.touches((0., 0.), 0.4)), [3, 1]);
        tree.remove(3);
        assert_eq!(tree.query(|_| true), [4, 2, 1]);
    }

    /// A leaf stays where it is until the box leaves its margin of .1, and also goes if the margin is far too large.
    #[test]
    fn a_leaf_moves_only_out_of_its_margin() {
        let mut tree = Tree::default();
        tree.add(1, box_at(0.));
        tree.add(2, box_at(0.));
        tree.shift(1, box_at(0.09));
        assert_eq!(tree.query(|_| true), [2, 1]);
        tree.shift(1, box_at(0.11));
        assert_eq!(tree.query(|_| true), [1, 2]);
        // LE of the squares, against the margin and not the box.
        assert!(box_at(0.).grown(MARGIN).touches((1.1, 0.), 0.5));
        assert!(!box_at(0.).grown(MARGIN).touches((1.11, 0.), 0.5));
    }

    #[test]
    fn a_row_of_leaves_stays_balanced() {
        let mut tree = Tree::default();
        for value in 0..64 {
            tree.add(value, box_at(value as f32 * 2.));
        }
        assert!(tree.nodes[tree.root.unwrap()].height <= 8);
        for value in 0..63 {
            tree.remove(value);
        }
        assert_eq!(tree.query(|_| true), [63]);
        assert_eq!(tree.nodes.len() - tree.free.len(), 1);
    }
}
