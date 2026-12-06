#[derive(Clone, Debug, PartialEq)]
pub struct Hunk {
    pub a0: usize,
    pub a1: usize,
    pub b0: usize,
    pub b1: usize,
}

pub fn lines(s: &str) -> Vec<&str> {
    s.split_inclusive('\n').collect()
}

pub fn is_binary(b: &[u8]) -> bool {
    b.iter().take(8000).any(|&c| c == 0) || std::str::from_utf8(b).is_err()
}

pub fn diff(a: &[&str], b: &[&str]) -> Vec<Hunk> {
    let mut pre = 0;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf] {
        suf += 1;
    }
    let a2 = &a[pre..a.len() - suf];
    let b2 = &b[pre..b.len() - suf];
    let mut hunks = myers(a2, b2);
    for h in hunks.iter_mut() {
        h.a0 += pre;
        h.a1 += pre;
        h.b0 += pre;
        h.b1 += pre;
    }
    hunks
}

fn myers(a: &[&str], b: &[&str]) -> Vec<Hunk> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    if n == 0 && m == 0 {
        return vec![];
    }
    if n == 0 || m == 0 {
        return vec![Hunk { a0: 0, a1: n as usize, b0: 0, b1: m as usize }];
    }
    let max = n + m;
    let limit = 4000.min(max);
    let off = max;
    let mut v = vec![0isize; 2 * max as usize + 2];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = false;
    'outer: for d in 0..=limit {
        trace.push(v.clone());
        let mut k = -d;
        while k <= d {
            let idx = (k + off) as usize;
            let mut x = if k == -d || (k != d && v[idx - 1] < v[idx + 1]) { v[idx + 1] } else { v[idx - 1] + 1 };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x >= n && y >= m {
                found = true;
                break 'outer;
            }
            k += 2;
        }
    }
    if !found {
        return vec![Hunk { a0: 0, a1: n as usize, b0: 0, b1: m as usize }];
    }
    let mut edits: Vec<(char, usize, usize)> = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (0..trace.len() as isize).rev() {
        let v = &trace[d as usize];
        let k = x - y;
        let idx = (k + off) as usize;
        let prev_k = if k == -d || (k != d && v[idx - 1] < v[idx + 1]) { k + 1 } else { k - 1 };
        let px = v[(prev_k + off) as usize];
        let py = px - prev_k;
        while x > px && y > py {
            x -= 1;
            y -= 1;
            edits.push(('=', x as usize, y as usize));
        }
        if d > 0 {
            if x == px {
                y -= 1;
                edits.push(('+', x as usize, y as usize));
            } else {
                x -= 1;
                edits.push(('-', x as usize, y as usize));
            }
        }
    }
    edits.reverse();
    let mut hunks: Vec<Hunk> = Vec::new();
    let (mut ai, mut bi) = (0usize, 0usize);
    let mut cur: Option<Hunk> = None;
    for (op, x, y) in edits {
        match op {
            '=' => {
                if let Some(h) = cur.take() {
                    hunks.push(h);
                }
                ai = x + 1;
                bi = y + 1;
            }
            '-' => {
                let h = cur.get_or_insert(Hunk { a0: ai, a1: ai, b0: bi, b1: bi });
                h.a1 = x + 1;
                ai = x + 1;
            }
            _ => {
                let h = cur.get_or_insert(Hunk { a0: ai, a1: ai, b0: bi, b1: bi });
                h.b1 = y + 1;
                bi = y + 1;
            }
        }
    }
    if let Some(h) = cur {
        hunks.push(h);
    }
    hunks
}

pub fn unified(old_name: &str, new_name: &str, a: &str, b: &str) -> String {
    let al = lines(a);
    let bl = lines(b);
    let hunks = diff(&al, &bl);
    if hunks.is_empty() {
        return String::new();
    }
    let mut out = format!("--- {old_name}\n+++ {new_name}\n");
    let ctx = 3;
    let mut i = 0;
    while i < hunks.len() {
        let mut j = i;
        while j + 1 < hunks.len() && hunks[j + 1].a0 <= hunks[j].a1 + 2 * ctx {
            j += 1;
        }
        let a0 = hunks[i].a0.saturating_sub(ctx);
        let a1 = (hunks[j].a1 + ctx).min(al.len());
        let b0 = hunks[i].b0.saturating_sub(ctx);
        let b1 = (hunks[j].b1 + ctx).min(bl.len());
        out.push_str(&format!("@@ -{},{} +{},{} @@\n", a0 + 1, a1 - a0, b0 + 1, b1 - b0));
        let mut pos = a0;
        for h in &hunks[i..=j] {
            for l in &al[pos..h.a0] {
                push_line(&mut out, ' ', l);
            }
            for l in &al[h.a0..h.a1] {
                push_line(&mut out, '-', l);
            }
            for l in &bl[h.b0..h.b1] {
                push_line(&mut out, '+', l);
            }
            pos = h.a1;
        }
        for l in &al[pos..a1] {
            push_line(&mut out, ' ', l);
        }
        i = j + 1;
    }
    out
}

fn push_line(out: &mut String, c: char, l: &str) {
    out.push(c);
    out.push_str(l);
    if !l.ends_with('\n') {
        out.push_str("\n\\ no newline at end\n");
    }
}

pub struct MergeResult {
    pub text: String,
    pub conflicts: usize,
}

pub fn merge3(base: &str, ours: &str, theirs: &str, ours_label: &str, theirs_label: &str) -> MergeResult {
    let bl = lines(base);
    let ol = lines(ours);
    let tl = lines(theirs);
    let ho = diff(&bl, &ol);
    let ht = diff(&bl, &tl);
    let mut out = String::new();
    let mut conflicts = 0;
    let (mut i, mut j, mut pos) = (0usize, 0usize, 0usize);
    let apply = |group: &[&Hunk], side: &[&str], start: usize, end: usize| -> String {
        let mut s = String::new();
        let mut cur = start;
        for h in group {
            for l in &bl[cur..h.a0] {
                s.push_str(l);
            }
            for l in &side[h.b0..h.b1] {
                s.push_str(l);
            }
            cur = h.a1;
        }
        for l in &bl[cur..end] {
            s.push_str(l);
        }
        s
    };
    while i < ho.len() || j < ht.len() {
        let start = match (ho.get(i), ht.get(j)) {
            (Some(a), Some(b)) => a.a0.min(b.a0),
            (Some(a), None) => a.a0,
            (None, Some(b)) => b.a0,
            _ => unreachable!(),
        };
        let mut end = start;
        let mut go: Vec<&Hunk> = Vec::new();
        let mut gt: Vec<&Hunk> = Vec::new();
        loop {
            let mut grew = false;
            if let Some(h) = ho.get(i) {
                if h.a0 <= end || (go.is_empty() && gt.is_empty() && h.a0 == start) {
                    end = end.max(h.a1);
                    go.push(h);
                    i += 1;
                    grew = true;
                }
            }
            if let Some(h) = ht.get(j) {
                if h.a0 <= end || (go.is_empty() && gt.is_empty() && h.a0 == start) {
                    end = end.max(h.a1);
                    gt.push(h);
                    j += 1;
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        for l in &bl[pos..start] {
            out.push_str(l);
        }
        let o = apply(&go, &ol, start, end);
        let t = apply(&gt, &tl, start, end);
        if gt.is_empty() || o == t {
            out.push_str(&o);
        } else if go.is_empty() {
            out.push_str(&t);
        } else {
            conflicts += 1;
            let nl = |s: &mut String| {
                if !s.is_empty() && !s.ends_with('\n') {
                    s.push('\n');
                }
            };
            out.push_str(&format!("<<<<<<< {ours_label}\n"));
            out.push_str(&o);
            nl(&mut out);
            out.push_str("||||||| base\n");
            for l in &bl[start..end] {
                out.push_str(l);
            }
            nl(&mut out);
            out.push_str("=======\n");
            out.push_str(&t);
            nl(&mut out);
            out.push_str(&format!(">>>>>>> {theirs_label}\n"));
        }
        pos = end;
    }
    for l in &bl[pos..] {
        out.push_str(l);
    }
    MergeResult { text: out, conflicts }
}

pub fn has_conflict_markers(s: &str) -> bool {
    s.lines().any(|l| l.starts_with("<<<<<<< ")) && s.lines().any(|l| l.starts_with(">>>>>>> "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(a: &str, b: &str) -> String {
        let al = lines(a);
        let bl = lines(b);
        let mut out = String::new();
        let mut pos = 0;
        for h in diff(&al, &bl) {
            out.extend(al[pos..h.a0].iter().copied());
            out.extend(bl[h.b0..h.b1].iter().copied());
            pos = h.a1;
        }
        out.extend(al[pos..].iter().copied());
        out
    }

    #[test]
    fn diff_reconstructs() {
        let cases = [
            ("a\nb\nc\n", "a\nx\nc\n"),
            ("", "new\n"),
            ("old\n", ""),
            ("a\nb\nc\nd\ne\n", "b\nc\nX\ne\nf\n"),
            ("same\n", "same\n"),
            ("1\n2\n3\n4\n5\n6\n7\n8\n", "0\n1\n2\n4\n5\n6\n7a\n8\n9\n"),
        ];
        for (a, b) in cases {
            assert_eq!(apply(a, b), b, "{a:?} -> {b:?}");
        }
    }

    #[test]
    fn clean_merge_of_separate_edits() {
        let base = "one\ntwo\nthree\nfour\nfive\nsix\n";
        let ours = "ONE\ntwo\nthree\nfour\nfive\nsix\n";
        let theirs = "one\ntwo\nthree\nfour\nfive\nSIX\n";
        let r = merge3(base, ours, theirs, "ours", "theirs");
        assert_eq!(r.conflicts, 0);
        assert_eq!(r.text, "ONE\ntwo\nthree\nfour\nfive\nSIX\n");
    }

    #[test]
    fn identical_edits_dont_conflict() {
        let r = merge3("a\nb\n", "a\nB\n", "a\nB\n", "o", "t");
        assert_eq!((r.conflicts, r.text.as_str()), (0, "a\nB\n"));
    }

    #[test]
    fn overlapping_edits_conflict_with_base() {
        let r = merge3("x\nshared\ny\n", "x\nmine\ny\n", "x\nyours\ny\n", "main", "feature");
        assert_eq!(r.conflicts, 1);
        assert!(r.text.contains("<<<<<<< main\nmine\n||||||| base\nshared\n=======\nyours\n>>>>>>> feature\n"));
        assert!(has_conflict_markers(&r.text));
    }

    #[test]
    fn one_side_only_takes_that_side() {
        let r = merge3("a\nb\nc\n", "a\nb\nc\n", "a\nc\nd\n", "o", "t");
        assert_eq!((r.conflicts, r.text.as_str()), (0, "a\nc\nd\n"));
    }
}
