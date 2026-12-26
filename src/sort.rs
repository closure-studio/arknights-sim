use std::cmp::Ordering;

/// LegacySortUtil.LegacySort 68223E8, the quicksort of old Mono (682693C). It is not stable: how it
/// picks its pivot and swaps decides the order of equal items, so no other sort may replace it.
pub(crate) fn legacy_sort<T: Clone>(items: &mut [T], mut compare: impl FnMut(&T, &T) -> Ordering) {
    let right = items.len() as isize - 1;
    sort(items, 0, right, &mut compare);
}

fn sort<T: Clone>(
    items: &mut [T],
    mut left: isize,
    right: isize,
    compare: &mut impl FnMut(&T, &T) -> Ordering,
) {
    while left < right {
        let (mut i, mut j) = (left, right);
        let pivot = items[(left + ((right - left) >> 1)) as usize].clone();
        loop {
            while i < right && compare(&items[i as usize], &pivot).is_lt() {
                i += 1;
            }
            while j > left && compare(&pivot, &items[j as usize]).is_lt() {
                j -= 1;
            }
            if i > j {
                break;
            }
            items.swap(i as usize, j as usize);
            i += 1;
            j -= 1;
        }
        if left < j {
            sort(items, left, j, compare);
        }
        if i >= right {
            return;
        }
        left = i;
    }
}

/// List.Sort with a Comparison, the introsort of .NET (7621118 -> 743FC0C -> 74400D8). It is not stable either.
pub(crate) fn list_sort<T: Clone>(items: &mut [T], mut compare: impl FnMut(&T, &T) -> Ordering) {
    // FloorLog2PlusOne 7440110.
    let depth = 2 * (usize::BITS - items.len().leading_zeros());
    introsort(items, depth, &mut compare);
}

/// 744015C.
fn introsort<T: Clone>(
    mut items: &mut [T],
    mut depth: u32,
    compare: &mut impl FnMut(&T, &T) -> Ordering,
) {
    while items.len() > 16 {
        if depth == 0 {
            heapsort(items, compare);
            return;
        }
        depth -= 1;
        let pivot = partition(items, compare);
        let (left, right) = items.split_at_mut(pivot);
        introsort(&mut right[1..], depth, compare);
        items = left;
    }
    match items.len() {
        2 => order(items, 0, 1, compare),
        3 => {
            for (a, b) in [(0, 1), (0, 2), (1, 2)] {
                order(items, a, b, compare);
            }
        }
        // 7440B4C: by insertion, behind equal ones.
        _ => items.sort_by(compare),
    }
}
/// SwapIfGreater.
fn order<T>(items: &mut [T], a: usize, b: usize, compare: &mut impl FnMut(&T, &T) -> Ordering) {
    if compare(&items[a], &items[b]).is_gt() {
        items.swap(a, b);
    }
}
/// PickPivotAndPartition 744019C, 74404C4: where the middle of the first, the middle and the last one ends up.
fn partition<T: Clone>(items: &mut [T], compare: &mut impl FnMut(&T, &T) -> Ordering) -> usize {
    let last = items.len() - 1;
    let middle = last / 2;
    for (a, b) in [(0, middle), (0, last), (middle, last)] {
        order(items, a, b, compare);
    }
    let pivot = items[middle].clone();
    items.swap(middle, last - 1);
    let (mut left, mut right) = (0, last - 1);
    loop {
        left += 1;
        while compare(&items[left], &pivot).is_lt() {
            left += 1;
        }
        right -= 1;
        while compare(&pivot, &items[right]).is_lt() {
            right -= 1;
        }
        if left >= right {
            items.swap(left, last - 1);
            return left;
        }
        items.swap(left, right);
    }
}
/// 74407D4.
fn heapsort<T: Clone>(items: &mut [T], compare: &mut impl FnMut(&T, &T) -> Ordering) {
    for root in (0..items.len() / 2).rev() {
        sink(items, root, compare);
    }
    for end in (1..items.len()).rev() {
        items.swap(0, end);
        sink(&mut items[..end], 0, compare);
    }
}
/// DownHeap 744092C: the left one of two equal children.
fn sink<T: Clone>(items: &mut [T], mut at: usize, compare: &mut impl FnMut(&T, &T) -> Ordering) {
    let own = items[at].clone();
    while 2 * at + 1 < items.len() {
        let mut child = 2 * at + 1;
        if child + 1 < items.len() && compare(&items[child], &items[child + 1]).is_lt() {
            child += 1;
        }
        if !compare(&own, &items[child]).is_lt() {
            break;
        }
        items[at] = items[child].clone();
        at = child;
    }
    items[at] = own;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// By hand from the listing: the middle of five is the pivot, and equal items change places.
    #[test]
    fn equal_items_end_up_where_the_swaps_put_them() {
        for (keys, order) in [
            (vec![1, 1], "ba"),
            (vec![1, 1, 1], "cba"),
            (vec![1, 1, 1, 1, 1], "decab"),
            (vec![2, 1, 1, 0], "dcba"),
            (vec![0, 1, 2, 3, 4], "abcde"),
            (vec![], ""),
        ] {
            let mut items: Vec<_> = keys.into_iter().zip('a'..).collect();
            legacy_sort(&mut items, |a, b| a.0.cmp(&b.0));
            let sorted: String = items.iter().map(|&(_, name)| name).collect();
            assert_eq!(sorted, order);
            assert!(items.is_sorted_by_key(|&(key, _)| key));
        }
    }

    fn sorted(keys: &[u32]) -> Vec<usize> {
        let mut items: Vec<_> = keys.iter().copied().zip(0..).collect();
        list_sort(&mut items, |a, b| a.0.cmp(&b.0));
        assert!(items.is_sorted_by_key(|&(key, _)| key));
        items.into_iter().map(|(_, index)| index).collect()
    }
    /// The orders of equal items that the introsort of .NET leaves, by hand from the listing.
    #[test]
    fn a_list_with_equal_items_is_sorted_as_the_runtime_does() {
        assert_eq!(sorted(&[1, 0, 0]), [1, 2, 0]);
        assert_eq!(sorted(&[1, 1, 0]), [2, 1, 0]);
        let mut keys = vec![1];
        keys.extend([0; 15]);
        let insertion: Vec<_> = (1..16).chain([0]).collect();
        assert_eq!(sorted(&keys), insertion);
        // Of 17 the pivot is in the middle, and the first one is not the first of the equal ones any more.
        keys.push(0);
        assert_eq!(sorted(&keys)[0], 8);
        // No list of a battle divides so badly that it gets here.
        let mut items: Vec<_> = [3, 1, 3, 2, 1].into_iter().zip('a'..).collect();
        heapsort(&mut items, &mut |a: &(i32, char), b: &(i32, char)| {
            a.0.cmp(&b.0)
        });
        let order: String = items.iter().map(|&(_, name)| name).collect();
        assert_eq!(order, "bedca");
    }
}
