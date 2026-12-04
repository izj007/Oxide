#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Context,
    Add,
    Del,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub text: String,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
}

pub fn compute_line_diff(before: &str, after: &str) -> Vec<DiffLine> {
    let a: Vec<&str> = before.split('\n').collect();
    let b: Vec<&str> = after.split('\n').collect();
    let mut result = Vec::new();
    let mut i = 0usize;
    let mut j = 0usize;

    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            result.push(DiffLine {
                kind: DiffLineKind::Context,
                text: a[i].to_string(),
                old_line: Some(i + 1),
                new_line: Some(j + 1),
            });
            i += 1;
            j += 1;
            continue;
        }

        let mut found_sync = false;
        'lookahead: for look_a in 0..=4 {
            for look_b in 0..=4 {
                if look_a == 0 && look_b == 0 {
                    continue;
                }
                if i + look_a < a.len() && j + look_b < b.len() && a[i + look_a] == b[j + look_b] {
                    for k in 0..look_a {
                        result.push(DiffLine {
                            kind: DiffLineKind::Del,
                            text: a[i + k].to_string(),
                            old_line: Some(i + k + 1),
                            new_line: None,
                        });
                    }
                    for k in 0..look_b {
                        result.push(DiffLine {
                            kind: DiffLineKind::Add,
                            text: b[j + k].to_string(),
                            old_line: None,
                            new_line: Some(j + k + 1),
                        });
                    }
                    i += look_a;
                    j += look_b;
                    found_sync = true;
                    break 'lookahead;
                }
            }
        }

        if !found_sync {
            if i < a.len() {
                result.push(DiffLine {
                    kind: DiffLineKind::Del,
                    text: a[i].to_string(),
                    old_line: Some(i + 1),
                    new_line: None,
                });
                i += 1;
            }
            if j < b.len() {
                result.push(DiffLine {
                    kind: DiffLineKind::Add,
                    text: b[j].to_string(),
                    old_line: None,
                    new_line: Some(j + 1),
                });
                j += 1;
            }
        }
    }
    result
}
