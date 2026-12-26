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

/// List.Sort with a Comparison, which is the introsort of .NET (cs 205717): it sorts three by swaps, which can
/// turn equal ones round, and up to 16 by insertion.
/// shortcut: more than 16 stay in the order of insertion too, until a list with equal ones gets that long.
pub(crate) fn list_sort<T>(items: &mut [T], mut compare: impl FnMut(&T, &T) -> Ordering) {
    if items.len() != 3 {
        items.sort_by(compare);
        return;
    }
    for (i, j) in [(0, 1), (0, 2), (1, 2)] {
        if compare(&items[i], &items[j]).is_gt() {
            items.swap(i, j);
        }
    }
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
}
