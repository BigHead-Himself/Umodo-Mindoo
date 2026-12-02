//! Word helpers shared with Whisper's side (python\recodoo\words.py, which stays Python): times as mm:ss.s, words
//! normalized for comparing, and matching two word lists (Python's difflib.SequenceMatcher, ported).

use std::collections::HashMap;

/// mm:ss.s from milliseconds (words.py fmt_t).
pub fn fmt_t(ms: f64) -> String {
    let s = (ms / 1000.0).max(0.0);
    format!("{:02}:{:04.1}", (s / 60.0).floor() as i64, s % 60.0)
}

/// A word for comparing: lower case, no punctuation (inner apostrophes kept).
pub fn norm(word: &str) -> String {
    let w: String = word.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '_' || *c == '\'').collect();
    w.trim_matches('\'').to_string()
}

/// difflib.SequenceMatcher(None, a, b, autojunk=False): the matching blocks (i, j, size), the last (len a, len b, 0).
fn matching_blocks(a: &[String], b: &[String]) -> Vec<(usize, usize, usize)> {
    let mut b2j: HashMap<&str, Vec<usize>> = HashMap::new();
    for (j, x) in b.iter().enumerate() {
        b2j.entry(x.as_str()).or_default().push(j);
    }
    let longest = |alo: usize, ahi: usize, blo: usize, bhi: usize| -> (usize, usize, usize) {
        let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0usize);
        let mut j2len: HashMap<usize, usize> = HashMap::new();
        for i in alo..ahi {
            let mut new: HashMap<usize, usize> = HashMap::new();
            if let Some(js) = b2j.get(a[i].as_str()) {
                for &j in js {
                    if j < blo {
                        continue;
                    }
                    if j >= bhi {
                        break;
                    }
                    let k = j.checked_sub(1).and_then(|p| j2len.get(&p)).copied().unwrap_or(0) + 1;
                    new.insert(j, k);
                    if k > bestsize {
                        besti = i + 1 - k;
                        bestj = j + 1 - k;
                        bestsize = k;
                    }
                }
            }
            j2len = new;
        }
        while besti > alo && bestj > blo && a[besti - 1] == b[bestj - 1] {
            besti -= 1;
            bestj -= 1;
            bestsize += 1;
        }
        while besti + bestsize < ahi && bestj + bestsize < bhi && a[besti + bestsize] == b[bestj + bestsize] {
            bestsize += 1;
        }
        (besti, bestj, bestsize)
    };
    let mut queue = vec![(0, a.len(), 0, b.len())];
    let mut blocks = Vec::new();
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = longest(alo, ahi, blo, bhi);
        if k > 0 {
            blocks.push((i, j, k));
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    blocks.sort();
    let mut out = Vec::new();
    let (mut i1, mut j1, mut k1) = (0, 0, 0);
    for (i2, j2, k2) in blocks {
        if i1 + k1 == i2 && j1 + k1 == j2 {
            k1 += k2;
        } else {
            if k1 > 0 {
                out.push((i1, j1, k1));
            }
            (i1, j1, k1) = (i2, j2, k2);
        }
    }
    if k1 > 0 {
        out.push((i1, j1, k1));
    }
    out.push((a.len(), b.len(), 0));
    out
}

/// (i, j) pairs of the same word in a and b, in order: difflib's opcodes over the normalized words; a run replaced
/// by a run as long (a mis-heard word) is paired up too.
pub fn match_words(a: &[String], b: &[String]) -> Vec<(usize, usize)> {
    let na: Vec<String> = a.iter().map(|x| norm(x)).collect();
    let nb: Vec<String> = b.iter().map(|x| norm(x)).collect();
    let mut pairs = Vec::new();
    let (mut i, mut j) = (0, 0);
    for (ai, bj, size) in matching_blocks(&na, &nb) {
        // 'replace' (both sides moved) as long on each side: paired
        if i < ai && j < bj && ai - i == bj - j {
            pairs.extend((i..ai).zip(j..bj));
        }
        pairs.extend((ai..ai + size).zip(bj..bj + size));
        i = ai + size;
        j = bj + size;
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn matches_like_difflib() {
        // difflib: equal 0-2/0-2, replace 2-3/2-3 (paired), equal 3-5/3-5, delete 5-6, equal 6-7/5-6
        let p = match_words(&w("Open the umodo menu, then extra click"), &w("open the komodo menu then click"));
        assert_eq!(p, vec![(0, 0), (1, 1), (2, 2), (3, 3), (4, 4), (6, 5)]);
        assert_eq!(match_words(&w("a b c d e f g h"), &w("x b c y e f q h z")), (0..8).map(|i| (i, i)).collect::<Vec<_>>());
        assert_eq!(
            match_words(&w("the cat sat on the mat the end"), &w("the the cat on mat the end end")),
            vec![(0, 1), (1, 2), (3, 3), (5, 4), (6, 5), (7, 6)]
        );
        assert_eq!(fmt_t(65_340.0), "01:05.3");
        assert_eq!(norm("'Don't!'"), "don't");
    }
}
