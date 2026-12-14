//! A small unified diff for the exact preview. Files here are config files
//! (tens to hundreds of lines), so a plain LCS table is plenty.

pub fn unified(old: &str, new: &str, label: &str, context: usize) -> String {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let ops = ops(&a, &b);
    if ops.iter().all(|o| matches!(o, Op::Same(..))) {
        return String::new();
    }
    let mut out = format!("--- {}\n+++ {}\n", label, label);
    // group into hunks with `context` lines around changes
    let n = ops.len();
    let mut i = 0;
    while i < n {
        if matches!(ops[i], Op::Same(..)) {
            i += 1;
            continue;
        }
        let start = i.saturating_sub(context);
        let mut end = i;
        let mut j = i;
        while j < n {
            if !matches!(ops[j], Op::Same(..)) {
                end = j;
                j += 1;
                continue;
            }
            // a run of Same: continue the hunk if a change follows within 2*context
            let run_end = (j..n).find(|&k| !matches!(ops[k], Op::Same(..))).unwrap_or(n);
            if run_end < n && run_end - j <= 2 * context {
                j = run_end;
            } else {
                break;
            }
        }
        let stop = (end + context + 1).min(n);
        let (mut ao, mut bo) = (0usize, 0usize);
        for op in &ops[..start] {
            match op {
                Op::Same(..) => {
                    ao += 1;
                    bo += 1
                }
                Op::Del(_) => ao += 1,
                Op::Add(_) => bo += 1,
            }
        }
        let (mut al, mut bl) = (0usize, 0usize);
        let mut body = String::new();
        for op in &ops[start..stop] {
            match op {
                Op::Same(s) => {
                    al += 1;
                    bl += 1;
                    body.push_str(&format!(" {}\n", s));
                }
                Op::Del(s) => {
                    al += 1;
                    body.push_str(&format!("-{}\n", s));
                }
                Op::Add(s) => {
                    bl += 1;
                    body.push_str(&format!("+{}\n", s));
                }
            }
        }
        out.push_str(&format!("@@ -{},{} +{},{} @@\n", ao + 1, al, bo + 1, bl));
        out.push_str(&body);
        i = stop;
    }
    out
}

enum Op<'a> {
    Same(&'a str),
    Del(&'a str),
    Add(&'a str),
}

fn ops<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<Op<'a>> {
    // trim common prefix/suffix first: most edits touch a few lines
    let mut pre = 0;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf] {
        suf += 1;
    }
    let am = &a[pre..a.len() - suf];
    let bm = &b[pre..b.len() - suf];
    let mut out: Vec<Op> = a[..pre].iter().map(|s| Op::Same(s)).collect();
    if am.len() * bm.len() > 4_000_000 {
        out.extend(am.iter().map(|s| Op::Del(s)));
        out.extend(bm.iter().map(|s| Op::Add(s)));
    } else {
        let (n, m) = (am.len(), bm.len());
        let mut t = vec![0u32; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                t[i * (m + 1) + j] = if am[i] == bm[j] {
                    t[(i + 1) * (m + 1) + j + 1] + 1
                } else {
                    t[(i + 1) * (m + 1) + j].max(t[i * (m + 1) + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && am[i] == bm[j] {
                out.push(Op::Same(am[i]));
                i += 1;
                j += 1;
            } else if i < n && (j == m || t[(i + 1) * (m + 1) + j] >= t[i * (m + 1) + j + 1]) {
                out.push(Op::Del(am[i]));
                i += 1;
            } else {
                out.push(Op::Add(bm[j]));
                j += 1;
            }
        }
    }
    out.extend(a[a.len() - suf..].iter().map(|s| Op::Same(s)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_is_empty() {
        assert_eq!(unified("a\nb\n", "a\nb\n", "f", 3), "");
    }

    #[test]
    fn shows_change_with_context() {
        let d = unified("a\nb\nc\n", "a\nB\nc\n", "f", 1);
        assert_eq!(d, "--- f\n+++ f\n@@ -1,3 +1,3 @@\n a\n-b\n+B\n c\n");
    }

    #[test]
    fn new_file() {
        let d = unified("", "x\n", "f", 3);
        assert!(d.contains("@@ -1,0 +1,1 @@\n+x\n"));
    }
}
