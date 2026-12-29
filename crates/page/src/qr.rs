//! A small encoder for QR codes: bytes, error correction level L, versions 1 to 20. It follows ISO/IEC 18004.
use base::{Result, fail};

/// The words of error correction in each block, and the number of blocks, by version. The first version is 1.
const VERSIONS: [(usize, usize); 20] = [
    (7, 1),
    (10, 1),
    (15, 1),
    (20, 1),
    (26, 1),
    (18, 2),
    (20, 2),
    (24, 2),
    (30, 2),
    (18, 4),
    (20, 4),
    (24, 4),
    (26, 4),
    (30, 4),
    (22, 6),
    (24, 6),
    (28, 6),
    (30, 6),
    (28, 7),
    (28, 8),
];
/// Three of these patterns tell a camera where the code is. Data that looks like one makes a code hard to read.
const FINDER: [bool; 7] = [true, false, true, true, true, false, true];

/// A square of modules. None is a place for data that has none yet.
type Grid = Vec<Vec<Option<bool>>>;

/// The rows of the code, true for dark, without the quiet zone around it.
pub fn encode(data: &[u8]) -> Result<Vec<Vec<bool>>> {
    let Some(version) = (1..=VERSIONS.len()).find(|version| 4 + length_bits(*version) + 8 * data.len() <= 8 * data_words(*version)) else {
        return fail("that is too long for this QR code");
    };
    let empty = frame(version);
    let bits: Vec<bool> = words_of(data, version).iter().flat_map(|word| (0..8).rev().map(move |bit| word >> bit & 1 == 1)).collect();
    let drawn = |mask: usize| {
        let mut grid = empty.clone();
        for (at, (row, column)) in places(&empty).into_iter().enumerate() {
            grid[row][column] = Some(bits.get(at).copied().unwrap_or(false) ^ is_flipped(mask, row, column));
        }
        write_format(&mut grid, mask);
        grid.into_iter().map(|row| row.into_iter().map(|dark| dark == Some(true)).collect()).collect::<Vec<Vec<bool>>>()
    };
    Ok((0..8).map(drawn).min_by_key(|code| penalty(code)).unwrap_or_default())
}

/// How the code stands in a terminal, where one column is as wide as half a line is high.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fit {
    /// The columns of one module.
    scale: usize,
    /// The modules of the white zone on each side.
    quiet: usize,
    /// Whether the words stand beside the code, and not below it.
    pub is_beside: bool,
}

impl Fit {
    /// The largest one for `code` in a terminal with so many columns and lines. `below` lines hold the words below the code.
    /// Beside it, they take `beside` columns, and one line stays for the question. None when nothing fits.
    pub fn largest(code: &[Vec<bool>], (columns, lines): (usize, usize), below: usize, beside: usize) -> Option<Fit> {
        // The standard asks for 4 white modules. The cameras of phones read a code with 2, so that comes before no code at all.
        let all = (1..=4)
            .rev()
            .flat_map(|scale| [(4, false), (4, true), (2, false), (2, true)].map(|(quiet, is_beside)| Fit { scale, quiet, is_beside }));
        all.into_iter().find(|fit| {
            let wide = (code.len() + 2 * fit.quiet) * fit.scale;
            let (more, under) = if fit.is_beside { (beside, 1) } else { (0, below) };
            wide + more <= columns && wide.div_ceil(2) + under <= lines
        })
    }
}

/// The code for a terminal, with the quiet zone around it: two rows of points in one line, black on white in any color scheme.
pub fn lines(code: &[Vec<bool>], fit: Fit) -> Vec<String> {
    let size = (code.len() + 2 * fit.quiet) * fit.scale;
    let is_dark = |row: usize, column: usize| {
        let of = |at: usize| (at / fit.scale).checked_sub(fit.quiet);
        of(row).zip(of(column)).and_then(|(row, column)| code.get(row)?.get(column)).copied().unwrap_or(false)
    };
    // Both are of the fixed part of the 256 colors, which no theme changes.
    let color = |row: usize, column: usize| if is_dark(row, column) { 16 } else { 231 };
    let cell = |row: usize, column: usize| format!("\x1b[38;5;{};48;5;{}m▀", color(row, column), color(row + 1, column));
    let line = |row: usize| (0..size).map(|column| cell(row, column)).collect::<String>() + "\x1b[0m";
    (0..size).step_by(2).map(line).collect()
}

/// The bits that say how long the data is.
fn length_bits(version: usize) -> usize {
    if version < 10 { 8 } else { 16 }
}

/// How many modules hold data and error correction.
fn modules(version: usize) -> usize {
    let count = (16 * version + 128) * version + 64;
    let marks = version / 7 + 2;
    match version {
        1 => count,
        2..7 => count - ((25 * marks - 10) * marks - 55),
        _ => count - ((25 * marks - 10) * marks - 55) - 36,
    }
}

fn data_words(version: usize) -> usize {
    let (correction, blocks) = VERSIONS[version - 1];
    modules(version) / 8 - correction * blocks
}

/// The product in GF(256) with the polynomial 0x11d.
fn times(a: u8, b: u8) -> u8 {
    (0..8).rev().fold(0, |out: u8, bit| {
        let carried = if out & 0x80 == 0 { 0 } else { 0x1d };
        out << 1 ^ carried ^ if b >> bit & 1 == 1 { a } else { 0 }
    })
}

/// The Reed-Solomon words of one block.
fn correction(data: &[u8], degree: usize) -> Vec<u8> {
    let (mut divisor, mut root) = (vec![0; degree], 1);
    divisor[degree - 1] = 1;
    for _ in 0..degree {
        for at in 0..degree {
            divisor[at] = times(divisor[at], root) ^ divisor.get(at + 1).copied().unwrap_or(0);
        }
        root = times(root, 2);
    }
    let mut rest = vec![0; degree];
    for byte in data {
        let factor = byte ^ rest[0];
        rest.rotate_left(1);
        rest[degree - 1] = 0;
        rest.iter_mut().zip(&divisor).for_each(|(rest, word)| *rest ^= times(*word, factor));
    }
    rest
}

/// The code words in their final order. The data fits in this version.
fn words_of(data: &[u8], version: usize) -> Vec<u8> {
    let size = data_words(version);
    // Four bits say that bytes follow. So each byte of the length and of the data lies over two words.
    let length = &(data.len() as u16).to_be_bytes()[2 - length_bits(version) / 8..];
    let (mut words, mut open) = (Vec::with_capacity(size), 0b0100_u8);
    for byte in length.iter().chain(data) {
        words.push(open << 4 | byte >> 4);
        open = byte & 15;
    }
    words.push(open << 4); // and the four zeros that end the data
    words.extend([0xec, 0x11].into_iter().cycle().take(size - words.len()));

    let (degree, count) = VERSIONS[version - 1];
    let (short, longer) = (size / count, size % count); // the last blocks have one word more
    let (first, last) = words.split_at(short * (count - longer));
    let blocks: Vec<&[u8]> = first.chunks(short).chain(last.chunks(short + 1)).collect();
    let checks: Vec<Vec<u8>> = blocks.iter().map(|block| correction(block, degree)).collect();
    let data = (0..=short).flat_map(|at| blocks.iter().filter_map(move |block| block.get(at)));
    data.chain((0..degree).flat_map(|at| checks.iter().map(move |check| &check[at]))).copied().collect()
}

/// A value with the bits behind it by which a reader repairs it.
fn with_check(value: u32, polynomial: u32, degree: u32) -> u32 {
    let mut rest = value << degree;
    for bit in (degree..32).rev() {
        if rest >> bit & 1 == 1 {
            rest ^= polynomial << (bit - degree);
        }
    }
    value << degree | rest
}

/// Where the alignment patterns are, on both axes.
fn marks_at(version: usize) -> Vec<usize> {
    if version == 1 {
        return Vec::new();
    }
    let (count, last) = (version / 7 + 2, version * 4 + 10);
    let step = (version * 4 + count * 2 + 1) / (count * 2 - 2) * 2;
    std::iter::once(6).chain((0..count - 1).rev().map(|at| last - step * at)).collect()
}

/// All that is the same in each code of a version.
fn frame(version: usize) -> Grid {
    let size = version * 4 + 17;
    let mut grid = vec![vec![None; size]; size];
    for (at, row) in grid.iter_mut().enumerate() {
        row[6] = Some(at % 2 == 0);
    }
    grid[6] = (0..size).map(|at| Some(at % 2 == 0)).collect();
    for middle in [(3, 3), (3, size - 4), (size - 4, 3)] {
        squares(&mut grid, middle, 4, &[2, 4]);
    }
    let marks = marks_at(version);
    for middle in marks.iter().flat_map(|row| marks.iter().map(move |column| (*row, *column))) {
        if ![(6, 6), (6, size - 7), (size - 7, 6)].contains(&middle) {
            squares(&mut grid, middle, 2, &[1]); // where no finder is
        }
    }
    if version >= 7 {
        let bits = with_check(version as u32, 0x1f25, 12);
        for at in 0..18 {
            let (far, near, dark) = (size - 11 + at % 3, at / 3, Some(bits >> at & 1 == 1));
            grid[far][near] = dark;
            grid[near][far] = dark;
        }
    }
    write_format(&mut grid, 0); // so that no data goes there
    grid
}

/// Squares around a middle, up to `reach` modules away from it. Those at the distances in `light` are light.
fn squares(grid: &mut Grid, middle: (usize, usize), reach: usize, light: &[usize]) {
    for (row, line) in grid.iter_mut().enumerate() {
        for (column, place) in line.iter_mut().enumerate() {
            let far = row.abs_diff(middle.0).max(column.abs_diff(middle.1));
            if far <= reach {
                *place = Some(!light.contains(&far));
            }
        }
    }
}

/// Write the level L and the mask, twice.
fn write_format(grid: &mut Grid, mask: usize) {
    let (size, bits) = (grid.len(), with_check(0b01 << 3 | mask as u32, 0x537, 10) ^ 0x5412);
    let around = [(0, 8), (1, 8), (2, 8), (3, 8), (4, 8), (5, 8), (7, 8), (8, 8), (8, 7), (8, 5), (8, 4), (8, 3), (8, 2), (8, 1), (8, 0)];
    for (at, (row, column)) in around.into_iter().enumerate() {
        let dark = Some(bits >> at & 1 == 1);
        grid[row][column] = dark;
        if at < 8 {
            grid[8][size - 1 - at] = dark;
        } else {
            grid[size - 15 + at][8] = dark;
        }
    }
    grid[size - 8][8] = Some(true);
}

/// The free modules, in the order in which the data goes in: two columns at a time, up and down.
fn places(grid: &Grid) -> Vec<(usize, usize)> {
    let size = grid.len();
    let mut out = Vec::new();
    // The column with the timing pattern is left out.
    for (turn, right) in (8..size).rev().step_by(2).chain([5, 3, 1]).enumerate() {
        for at in 0..size {
            let row = if turn % 2 == 0 { size - 1 - at } else { at };
            out.extend([right, right - 1].into_iter().filter(|column| grid[row][*column].is_none()).map(|column| (row, column)));
        }
    }
    out
}

fn is_flipped(mask: usize, row: usize, column: usize) -> bool {
    let product = row * column;
    0 == match mask {
        0 => (row + column) % 2,
        1 => row % 2,
        2 => column % 3,
        3 => (row + column) % 3,
        4 => (row / 2 + column / 3) % 2,
        5 => product % 2 + product % 3,
        6 => (product % 2 + product % 3) % 2,
        _ => ((row + column) % 2 + product % 3) % 2,
    }
}

/// How hard the code is to read, as the standard counts it.
fn penalty(code: &[Vec<bool>]) -> usize {
    let size = code.len();
    let columns = (0..size).map(|column| code.iter().map(|row| row[column]).collect::<Vec<_>>());
    let lines: usize = code.iter().cloned().chain(columns).map(|line| line_penalty(&line)).sum();
    let squares = code.windows(2).flat_map(|two| two[0].windows(2).zip(two[1].windows(2)));
    let plain = squares.filter(|(above, below)| above == below && above[0] == above[1]).count();
    let dark = code.iter().flatten().filter(|dark| **dark).count();
    lines + 3 * plain + 10 * ((dark * 20).abs_diff(size * size * 10) / (size * size))
}

fn line_penalty(line: &[bool]) -> usize {
    let runs = line.chunk_by(|one, next| one == next).map(<[bool]>::len);
    let long: usize = runs.filter(|run| *run >= 5).map(|run| run - 2).sum();
    let is_light = |from: usize, to: usize| !line[from.min(line.len())..to.min(line.len())].contains(&true);
    let finders = line.windows(7).enumerate().filter(|(at, seven)| {
        *seven == FINDER && (is_light(at.saturating_sub(4), *at) || is_light(at + 7, at + 11)) // the edge counts as light
    });
    long + 40 * finders.count()
}

#[cfg(test)]
mod too_long {
    #[test]
    fn a_text_that_no_code_holds_is_refused() {
        assert!(super::encode(&[b'x'; 858]).is_ok() && super::encode(&[b'x'; 859]).is_err());
    }
}

#[cfg(test)]
mod fits {
    use super::*;

    /// The words below take 5 lines, or 41 columns beside the code.
    fn fit(code: &[Vec<bool>], size: (usize, usize)) -> Option<Fit> {
        Fit::largest(code, size, 5, 41)
    }

    #[test]
    fn the_code_is_as_large_as_the_window_lets_it_be_and_never_larger() {
        let code = encode(&[b'x'; 280]).expect("a code"); // as long as a sign-in
        assert_eq!(code.len(), 61);
        let of = |scale, quiet, is_beside| Some(Fit { scale, quiet, is_beside });
        for (size, wanted) in [
            ((300, 160), of(4, 4, false)),
            ((160, 80), of(2, 4, false)),
            ((80, 40), of(1, 4, false)),
            ((120, 36), of(1, 4, true)), // wide and low: the words go beside it
            ((80, 38), of(1, 2, false)),
            ((110, 34), of(1, 2, true)),
            ((110, 33), None),
            ((64, 80), None),
            ((80, 24), None),
            ((0, 0), None),
        ] {
            assert_eq!(fit(&code, size), wanted, "{size:?}");
        }
        for columns in (60..400).step_by(23) {
            for rows in (20..200).step_by(7) {
                let Some(fit) = fit(&code, (columns, rows)) else { continue };
                let drawn = lines(&code, fit);
                let wide = drawn[0].matches('▀').count();
                assert!(wide + if fit.is_beside { 41 } else { 0 } <= columns, "{columns} x {rows}");
                assert!(drawn.len() + if fit.is_beside { 1 } else { 5 } <= rows, "{columns} x {rows}");
            }
        }
    }

    #[test]
    fn a_larger_code_has_the_same_modules() {
        let code = encode(b"https://example.org").expect("a code");
        for scale in 1..=4 {
            let drawn = lines(&code, Fit { scale, quiet: 4, is_beside: false });
            // Each half of a line is one row of points: the front color is the upper one.
            let points: Vec<Vec<bool>> = drawn
                .iter()
                .flat_map(|line| {
                    let cells: Vec<&str> = line.split('▀').filter(|cell| cell.contains("38;5;")).collect();
                    ["38;5;16;", "48;5;16m"].map(|dark| cells.iter().map(|cell| cell.contains(dark)).collect())
                })
                .collect();
            for (row, modules) in code.iter().enumerate() {
                for (column, dark) in modules.iter().enumerate() {
                    for (down, right) in [(0, 0), (scale - 1, scale - 1)] {
                        assert_eq!(points[(row + 4) * scale + down][(column + 4) * scale + right], *dark, "{scale}: {row}, {column}");
                    }
                }
            }
        }
    }
}
