//! The longest common subsequence of two lists of lines (Algorithm::Diff `LCSidx`): `runtime/diff` and
//! `okkama fmt --check`'s diff (#1198). No provider and no host, so the compiler (wasm32 too) has it.

use std::collections::HashMap;
use std::rc::Rc;

/// `_replaceNextLargerWith`: индекс замены или None.
fn replace_next_larger(array: &mut Vec<usize>, value: usize, high: Option<usize>) -> Option<usize> {
    let top = match high {
        None | Some(0) => array.len() as i64 - 1,
        Some(high) => high as i64,
    };
    if top == -1 || value > *array.last().expect("non-empty when top >= 0") {
        array.push(value);
        return Some((top + 1) as usize);
    }
    let (mut low, mut top) = (0i64, top);
    while low <= top {
        let index = ((top + low) / 2) as usize;
        let found = array[index];
        if value == found {
            return None;
        } else if value > found {
            low = index as i64 + 1;
        } else {
            top = index as i64 - 1;
        }
    }
    array[low as usize] = value;
    Some(low as usize)
}

struct Link {
    previous: Option<Rc<Link>>,
    i: usize,
    j: usize,
}

/// For each line of `a`, the line of `b` it is matched with in one longest common subsequence.
/// The common prefix and suffix are matched first; no limit on the size.
pub fn lcs(a: &[String], b: &[String]) -> Vec<Option<usize>> {
    let mut matched = vec![None; a.len()];
    let (mut a_start, mut b_start) = (0i64, 0i64);
    let (mut a_finish, mut b_finish) = (a.len() as i64 - 1, b.len() as i64 - 1);
    while a_start <= a_finish && b_start <= b_finish && a[a_start as usize] == b[b_start as usize] {
        matched[a_start as usize] = Some(b_start as usize);
        a_start += 1;
        b_start += 1;
    }
    while a_start <= a_finish
        && b_start <= b_finish
        && a[a_finish as usize] == b[b_finish as usize]
    {
        matched[a_finish as usize] = Some(b_finish as usize);
        a_finish -= 1;
        b_finish -= 1;
    }
    let mut positions: HashMap<&str, Vec<usize>> = HashMap::new();
    for index in b_start..=b_finish {
        positions
            .entry(b[index as usize].as_str())
            .or_default()
            .insert(0, index as usize);
    }
    let mut thresh: Vec<usize> = Vec::new();
    let mut links: Vec<Option<Rc<Link>>> = Vec::new();
    for i in a_start..=a_finish {
        let Some(matches) = positions.get(a[i as usize].as_str()) else {
            continue;
        };
        let mut k: Option<usize> = Some(0);
        for &j in matches {
            match k {
                Some(at) if at != 0 && thresh[at] > j && thresh[at - 1] < j => thresh[at] = j,
                _ => k = replace_next_larger(&mut thresh, j, k),
            }
            if let Some(at) = k {
                while links.len() <= at {
                    links.push(None);
                }
                let previous = if at > 0 { links[at - 1].clone() } else { None };
                links[at] = Some(Rc::new(Link {
                    previous,
                    i: i as usize,
                    j,
                }));
            }
        }
    }
    if !thresh.is_empty() {
        let mut link = links[thresh.len() - 1].clone();
        while let Some(current) = link {
            matched[current.i] = Some(current.j);
            link = current.previous.clone();
        }
    }
    matched
}
