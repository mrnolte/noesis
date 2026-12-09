//! Graph algorithms over nodes numbered `0..n`, for hierarchies and import graphs.

/// The strongly connected parts of the graph whose node `v` has the edges `next[v]` (Tarjan, without recursion):
/// the number of the part of each node. Nodes in a cycle share a part; every other node has one of its own. Parts
/// are numbered in the order they close, so a part's successors outside it have smaller numbers.
pub fn strongly_connected(next: &[Vec<u32>]) -> Vec<u32> {
    const NONE: u32 = u32::MAX;
    let n = next.len();
    let mut index = vec![NONE; n];
    let mut low = vec![0u32; n];
    let mut on_stack = vec![false; n];
    let mut part = vec![NONE; n];
    let mut stack: Vec<u32> = Vec::new();
    let mut counter = 0u32;
    let mut parts = 0u32;
    for start in 0..u32::try_from(n).unwrap_or(u32::MAX) {
        if index[start as usize] != NONE {
            continue;
        }
        // (node, position in its list of edges)
        let mut path: Vec<(u32, usize)> = vec![(start, 0)];
        index[start as usize] = counter;
        low[start as usize] = counter;
        counter += 1;
        stack.push(start);
        on_stack[start as usize] = true;
        while let Some((node, at)) = path.last().copied() {
            let v = node as usize;
            if let Some(&w) = next[v].get(at) {
                if let Some(last) = path.last_mut() {
                    last.1 += 1;
                }
                let u = w as usize;
                if index[u] == NONE {
                    index[u] = counter;
                    low[u] = counter;
                    counter += 1;
                    stack.push(w);
                    on_stack[u] = true;
                    path.push((w, 0));
                } else if on_stack[u] {
                    low[v] = low[v].min(index[u]);
                }
                continue;
            }
            path.pop();
            if let Some(&(parent, _)) = path.last() {
                low[parent as usize] = low[parent as usize].min(low[v]);
            }
            if low[v] == index[v] {
                while let Some(w) = stack.pop() {
                    on_stack[w as usize] = false;
                    part[w as usize] = parts;
                    if w == node {
                        break;
                    }
                }
                parts += 1;
            }
        }
    }
    part
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_share_a_part_and_others_stand_alone() {
        // 0 → 1 → 2 → 1, 3 → 3, 4 → 0
        let part = strongly_connected(&[vec![1], vec![2], vec![1], vec![3], vec![0]]);
        assert_eq!(part[1], part[2]);
        assert_ne!(part[0], part[1]);
        assert_ne!(part[3], part[0]);
        assert_ne!(part[4], part[0]);
        // Successors outside a part close first.
        assert!(part[1] < part[0] && part[0] < part[4]);
    }

    #[test]
    fn empty_and_deep_graphs() {
        assert!(strongly_connected(&[]).is_empty());
        // A chain far deeper than a call stack, closed into one cycle.
        let n: u32 = 200_000;
        let next: Vec<Vec<u32>> = (0..n).map(|v| vec![(v + 1) % n]).collect();
        let part = strongly_connected(&next);
        assert!(part.iter().all(|p| *p == part[0]));
    }
}
