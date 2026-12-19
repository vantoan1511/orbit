#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Context,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffRowPair {
    pub left: Option<DiffLine>,
    pub right: Option<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YamlDiff {
    pub lines: Vec<DiffLine>,
    pub added_count: usize,
    pub removed_count: usize,
    pub is_create: bool,
}

const MAX_LCS_CELLS: usize = 250_000;

pub fn compute_yaml_diff(live_yaml: &str, proposed_yaml: &str, is_create: bool) -> YamlDiff {
    if is_create {
        let lines: Vec<DiffLine> = proposed_yaml
            .lines()
            .enumerate()
            .map(|(idx, line)| DiffLine {
                kind: DiffLineKind::Added,
                old_line: None,
                new_line: Some(idx + 1),
                content: line.to_string(),
            })
            .collect();
        let added_count = lines.len();
        return YamlDiff {
            lines,
            added_count,
            removed_count: 0,
            is_create: true,
        };
    }

    let old_lines: Vec<&str> = live_yaml.lines().collect();
    let new_lines: Vec<&str> = proposed_yaml.lines().collect();

    let mut prefix = 0;
    let min_len = old_lines.len().min(new_lines.len());
    while prefix < min_len && old_lines[prefix] == new_lines[prefix] {
        prefix += 1;
    }

    let mut suffix = 0;
    while suffix < old_lines.len() - prefix
        && suffix < new_lines.len() - prefix
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mid_old = &old_lines[prefix..old_lines.len() - suffix];
    let mid_new = &new_lines[prefix..new_lines.len() - suffix];

    let mut lines = Vec::with_capacity(old_lines.len().max(new_lines.len()));
    let mut added_count = 0;
    let mut removed_count = 0;

    for (idx, content) in old_lines[..prefix].iter().enumerate() {
        lines.push(DiffLine {
            kind: DiffLineKind::Context,
            old_line: Some(idx + 1),
            new_line: Some(idx + 1),
            content: (*content).to_string(),
        });
    }

    if !mid_old.is_empty() || !mid_new.is_empty() {
        let cells = mid_old.len().saturating_mul(mid_new.len());
        if cells > MAX_LCS_CELLS {
            for (idx, content) in mid_old.iter().enumerate() {
                removed_count += 1;
                lines.push(DiffLine {
                    kind: DiffLineKind::Removed,
                    old_line: Some(prefix + idx + 1),
                    new_line: None,
                    content: (*content).to_string(),
                });
            }
            for (idx, content) in mid_new.iter().enumerate() {
                added_count += 1;
                lines.push(DiffLine {
                    kind: DiffLineKind::Added,
                    old_line: None,
                    new_line: Some(prefix + idx + 1),
                    content: (*content).to_string(),
                });
            }
        } else {
            let m = mid_old.len();
            let n = mid_new.len();
            let stride = n + 1;
            let mut dp = vec![0u32; (m + 1) * stride];

            for i in (0..m).rev() {
                for j in (0..n).rev() {
                    dp[i * stride + j] = if mid_old[i] == mid_new[j] {
                        dp[(i + 1) * stride + (j + 1)] + 1
                    } else {
                        dp[(i + 1) * stride + j].max(dp[i * stride + (j + 1)])
                    };
                }
            }

            let mut i = 0;
            let mut j = 0;
            while i < m || j < n {
                if i < m && j < n && mid_old[i] == mid_new[j] {
                    lines.push(DiffLine {
                        kind: DiffLineKind::Context,
                        old_line: Some(prefix + i + 1),
                        new_line: Some(prefix + j + 1),
                        content: mid_old[i].to_string(),
                    });
                    i += 1;
                    j += 1;
                } else if i < m && (j == n || dp[(i + 1) * stride + j] >= dp[i * stride + (j + 1)])
                {
                    removed_count += 1;
                    lines.push(DiffLine {
                        kind: DiffLineKind::Removed,
                        old_line: Some(prefix + i + 1),
                        new_line: None,
                        content: mid_old[i].to_string(),
                    });
                    i += 1;
                } else if j < n {
                    added_count += 1;
                    lines.push(DiffLine {
                        kind: DiffLineKind::Added,
                        old_line: None,
                        new_line: Some(prefix + j + 1),
                        content: mid_new[j].to_string(),
                    });
                    j += 1;
                }
            }
        }
    }

    let old_suffix_start = old_lines.len() - suffix;
    let new_suffix_start = new_lines.len() - suffix;
    for offset in 0..suffix {
        lines.push(DiffLine {
            kind: DiffLineKind::Context,
            old_line: Some(old_suffix_start + offset + 1),
            new_line: Some(new_suffix_start + offset + 1),
            content: old_lines[old_suffix_start + offset].to_string(),
        });
    }

    YamlDiff {
        lines,
        added_count,
        removed_count,
        is_create: false,
    }
}

pub fn build_side_by_side_rows(diff: &YamlDiff) -> Vec<DiffRowPair> {
    let mut rows = Vec::with_capacity(diff.lines.len());
    let mut i = 0;

    while i < diff.lines.len() {
        if diff.lines[i].kind == DiffLineKind::Context {
            let line = diff.lines[i].clone();
            rows.push(DiffRowPair {
                left: Some(line.clone()),
                right: Some(line),
            });
            i += 1;
            continue;
        }

        let rem_start = i;
        while i < diff.lines.len() && diff.lines[i].kind == DiffLineKind::Removed {
            i += 1;
        }
        let rem_end = i;

        let add_start = i;
        while i < diff.lines.len() && diff.lines[i].kind == DiffLineKind::Added {
            i += 1;
        }
        let add_end = i;

        let rem_len = rem_end - rem_start;
        let add_len = add_end - add_start;
        let pair_len = rem_len.max(add_len);

        for offset in 0..pair_len {
            let left = (offset < rem_len).then(|| diff.lines[rem_start + offset].clone());
            let right = (offset < add_len).then(|| diff.lines[add_start + offset].clone());
            rows.push(DiffRowPair { left, right });
        }
    }

    rows
}

#[cfg(test)]
#[path = "tests/yaml_diff.rs"]
mod tests;
