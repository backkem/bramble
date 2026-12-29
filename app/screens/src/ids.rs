//! A box's id as it is written on a screen: its beginning, in groups of four, and as much of it as tells it
//! from every other.

/// How much of an id is written at the least: as much as the owner's tools print.
const SHORT: usize = 16;
/// And beside a name.
pub(crate) const BESIDE: usize = 8;
/// The ids are written in groups of so many.
const GROUP: usize = 4;

/// The first `most` characters of `id`, in groups.
pub fn grouped(id: &str, most: usize) -> String {
    let mut out = String::new();
    for (i, c) in id.chars().take(most).enumerate() {
        if i > 0 && i % GROUP == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Each of `ids` as it is written among the others, in their order. Those that begin alike are written as far
/// as they must be to differ, in whole groups; two that are the same are written whole.
pub fn told_apart(ids: &[&str]) -> Vec<String> {
    apart(ids, SHORT)
}

/// The same, at the least `least` characters of each.
pub(crate) fn apart(ids: &[&str], least: usize) -> Vec<String> {
    let alike = |a: &str, b: &str| a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count();
    let mut order: Vec<usize> = (0..ids.len()).collect();
    order.sort_by_key(|i| ids[*i]);
    // In this order the one most like another is beside it.
    let mut out = vec![String::new(); ids.len()];
    for (at, i) in order.iter().enumerate() {
        let id = ids[*i];
        let beside = [at.checked_sub(1), at.checked_add(1)];
        let beside = beside.into_iter().flatten().filter_map(|at| order.get(at));
        let shared = beside
            .map(|other| alike(id, ids[*other]))
            .max()
            .unwrap_or(0);
        let most = (shared + 1).next_multiple_of(GROUP).max(least);
        out[*i] = grouped(id, most);
    }
    out
}

/// A line of the box's with every id and hash in it as its first digits: they are all alike to the eye, and one alone is wider
/// than a column.
pub(crate) fn shortened(line: &str) -> String {
    let mut short = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(|c: char| c.is_ascii_hexdigit()) {
        let (before, digits) = rest.split_at(at);
        let long = digits.find(|c: char| !c.is_ascii_hexdigit());
        let (digits, after) = digits.split_at(long.unwrap_or(digits.len()));
        short += before;
        match digits.get(..8) {
            Some(first) if digits.len() >= 32 => short += &format!("{first}\u{2026}"),
            _ => short += digits,
        }
        rest = after;
    }
    short + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_has_the_beginnings_of_its_ids() {
        let id = "cac5df241e53dde0".repeat(4);
        let line = format!("named node={id} name=Caf\u{e9} added key=@{id}/ep");
        assert_eq!(
            shortened(&line),
            "named node=cac5df24\u{2026} name=Caf\u{e9} added key=@cac5df24\u{2026}/ep"
        );
        assert_eq!(
            shortened("version=117855581062037504"),
            "version=117855581062037504"
        );
    }

    #[test]
    fn an_id_is_written_as_the_tools_print_it() {
        let id = "51d30a7e96bc2f48c0ffee";
        assert_eq!(told_apart(&[id]), ["51d3 0a7e 96bc 2f48"]);
        assert_eq!(grouped(id, 8), "51d3 0a7e");
        assert_eq!(told_apart(&["ab"]), ["ab"]);
    }

    #[test]
    fn those_that_begin_alike_differ() {
        let same = "4f2a91c077be02d5";
        let ids = [
            format!("{same}aaaa1111"),
            "c2a790e15b33f8040000".to_owned(),
            format!("{same}aaaa2222"),
            format!("{same}bbbb"),
        ];
        let told = told_apart(&ids.each_ref().map(String::as_str));
        assert_eq!(told[0], "4f2a 91c0 77be 02d5 aaaa 1111");
        assert_eq!(told[1], "c2a7 90e1 5b33 f804");
        assert_eq!(told[2], "4f2a 91c0 77be 02d5 aaaa 2222");
        assert_eq!(told[3], "4f2a 91c0 77be 02d5 bbbb");
    }

    /// Of many ids made of few different characters, no two are written alike.
    #[test]
    fn no_two_are_written_alike() {
        let mut seed = 7_u64;
        let mut ids: Vec<String> = (0..500)
            .map(|_| {
                let digit = |_| {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    if (seed >> 40).is_multiple_of(9) {
                        'b'
                    } else {
                        'a'
                    }
                };
                (0..64).map(digit).collect()
            })
            .collect();
        ids.sort();
        ids.dedup();
        let told = told_apart(&ids.iter().map(String::as_str).collect::<Vec<_>>());
        let mut once = told.clone();
        once.sort();
        once.dedup();
        assert_eq!(once.len(), ids.len());
        for (id, told) in ids.iter().zip(told) {
            assert!(id.starts_with(&told.replace(' ', "")));
        }
    }
}
