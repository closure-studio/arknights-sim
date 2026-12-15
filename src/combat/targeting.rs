pub(super) fn in_range(row: usize, col: usize, pos: [f64; 2], range: f64) -> bool {
    let dr = row as f64 - pos[0];
    let dc = col as f64 - pos[1];
    dr * dr + dc * dc <= range * range
}
