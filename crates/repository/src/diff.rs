//! The difference between two texts, in the form of `diff -u`.

/// Lines around a change.
const AROUND: usize = 3;
/// Above so many pairs of lines, what is between the common start and the common end counts as one change.
const MOST: usize = 25_000_000;

/// "" for two equal texts.
pub fn unified(old: &str, new: &str, old_name: &str, new_name: &str) -> String {
    let steps = steps(&old.split_inclusive('\n').collect::<Vec<_>>(), &new.split_inclusive('\n').collect::<Vec<_>>());
    let changes: Vec<usize> = steps.iter().enumerate().filter(|(_, (sign, _))| *sign != ' ').map(|(at, _)| at).collect();
    if changes.is_empty() {
        return String::new();
    }
    let mut out = format!("--- {old_name}\n+++ {new_name}\n");
    // Two changes with less than two edges between them are one part.
    for part in changes.chunk_by(|one, next| next - one <= 2 * AROUND + 1) {
        let (from, to) = (part[0].saturating_sub(AROUND), (part[part.len() - 1] + AROUND + 1).min(steps.len()));
        let count = |steps: &[(char, &str)], other: char| steps.iter().filter(|(sign, _)| *sign != other).count();
        let range = |other: char| {
            let (before, here) = (count(&steps[..from], other), count(&steps[from..to], other));
            format!("{},{here}", if here == 0 { before } else { before + 1 })
        };
        out += &format!("@@ -{} +{} @@\n", range('+'), range('-'));
        for (sign, line) in &steps[from..to] {
            out.push(*sign);
            out += line;
            if !line.ends_with('\n') {
                out += "\n\\ No newline at end of file\n";
            }
        }
    }
    out
}

/// Each line with ' ' when both have it, '-' for the old text alone, and '+' for the new one.
fn steps<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<(char, &'a str)> {
    let start = old.iter().zip(new).take_while(|(one, other)| one == other).count();
    let end = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(one, other)| one == other).count();
    let (a, b) = (&old[start..old.len() - end], &new[start..new.len() - end]);
    let mut out: Vec<(char, &str)> = old[..start].iter().map(|line| (' ', *line)).collect();
    let (mut i, mut j) = (0, 0);
    if a.len().saturating_mul(b.len()) <= MOST {
        // The longest common part of each two rests.
        let width = b.len() + 1;
        let mut longest = vec![0u32; (a.len() + 1) * width];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                let (down, right) = (longest[(i + 1) * width + j], longest[i * width + j + 1]);
                longest[i * width + j] = if a[i] == b[j] { longest[(i + 1) * width + j + 1] + 1 } else { down.max(right) };
            }
        }
        while i < a.len() && j < b.len() {
            if a[i] == b[j] {
                out.push((' ', a[i]));
                (i, j) = (i + 1, j + 1);
            } else if longest[(i + 1) * width + j] >= longest[i * width + j + 1] {
                out.push(('-', a[i]));
                i += 1;
            } else {
                out.push(('+', b[j]));
                j += 1;
            }
        }
    }
    out.extend(a[i..].iter().map(|line| ('-', *line)));
    out.extend(b[j..].iter().map(|line| ('+', *line)));
    out.extend(old[old.len() - end..].iter().map(|line| (' ', *line)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_difference_has_the_form_that_everybody_reads() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n13\n14\n";
        let new = old.replace("2\n3\n", "2\nx\n3\n").replace("13\n14\n", "14");
        assert_eq!(unified(old, old, "a", "b"), "");
        let wanted = "--- a\n+++ b\n@@ -1,5 +1,6 @@\n 1\n 2\n+x\n 3\n 4\n 5\n@@ -10,5 +11,4 @@\n 10\n 11\n 12\n-13\n-14\n+14\n\\ No newline at end of file\n";
        assert_eq!(unified(old, &new, "a", "b"), wanted);
        assert_eq!(unified("", "a\n", "a", "b"), "--- a\n+++ b\n@@ -0,0 +1,1 @@\n+a\n");
    }
}
