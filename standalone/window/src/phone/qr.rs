//! The square code a phone's camera reads (ISO/IEC 18004): bytes only, at level M, which survives 15% of dirt. Up to
//! version 10, which is far more than an address needs.

/// For each version: the correction bytes of a block, the blocks, all bytes, and where the small squares are.
const SIZES: [(usize, usize, usize, &[i32]); 10] = [
    (10, 1, 26, &[]),
    (16, 1, 44, &[6, 18]),
    (26, 1, 70, &[6, 22]),
    (18, 2, 100, &[6, 26]),
    (24, 2, 134, &[6, 30]),
    (16, 4, 172, &[6, 34]),
    (18, 4, 196, &[6, 22, 38]),
    (22, 4, 242, &[6, 24, 42]),
    (22, 5, 292, &[6, 26, 46]),
    (26, 5, 346, &[6, 28, 50]),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub wide: usize,
    dark: Vec<bool>,
    /// Squares with a fixed meaning, which no mask changes.
    fixed: Vec<bool>,
}

/// Multiplies in the field the correction is made in.
fn times(a: u8, b: u8) -> u8 {
    (0..8).rev().fold(0u8, |sum, i| (sum << 1) ^ ((sum >> 7) * 0x1d) ^ (((b >> i) & 1) * a))
}

/// The bytes that let a reader put damaged ones right.
fn correction(data: &[u8], count: usize) -> Vec<u8> {
    let mut divisor = vec![0; count];
    divisor[count - 1] = 1;
    let mut root = 1;
    for _ in 0..count {
        for i in 0..count {
            divisor[i] = times(divisor[i], root) ^ divisor.get(i + 1).copied().unwrap_or(0);
        }
        root = times(root, 2);
    }
    let mut rest = vec![0; count];
    for byte in data {
        let lead = byte ^ rest.remove(0);
        rest.push(0);
        rest.iter_mut().zip(&divisor).for_each(|(r, d)| *r ^= times(*d, lead));
    }
    rest
}

/// All the bytes of a code, in the order they are drawn, and its version.
fn bytes(text: &[u8]) -> Option<(usize, Vec<u8>)> {
    let room = |v: usize| SIZES[v - 1].2 - SIZES[v - 1].0 * SIZES[v - 1].1;
    // How long the text is takes two bytes from version 10 on.
    let head = |v: usize| if v < 10 { 12 } else { 20 };
    let version = (1..=SIZES.len()).find(|v| head(*v) + text.len() * 8 <= room(*v) * 8)?;
    let mut bits: Vec<bool> = vec![];
    let mut put = |value: usize, count: usize| bits.extend((0..count).rev().map(|i| value >> i & 1 == 1));
    put(0b0100, 4);
    put(text.len(), head(version) - 4);
    text.iter().for_each(|b| put(usize::from(*b), 8));
    let all = room(version) * 8;
    bits.resize(all.min(bits.len() + 4), false);
    bits.resize(bits.len().next_multiple_of(8), false);
    let mut data: Vec<u8> = bits.chunks(8).map(|byte| byte.iter().fold(0, |all, bit| all << 1 | u8::from(*bit))).collect();
    let filler = [0xec, 0x11].into_iter().cycle().take(room(version) - data.len());
    data.extend(filler);

    let (extra, count, _, _) = SIZES[version - 1];
    // The last blocks are a byte longer when it does not divide.
    let (short, long) = (data.len() / count, data.len() % count);
    let mut blocks: Vec<&[u8]> = vec![];
    let mut rest = data.as_slice();
    for i in 0..count {
        let (block, more) = rest.split_at(short + usize::from(i >= count - long));
        blocks.push(block);
        rest = more;
    }
    let fixes: Vec<_> = blocks.iter().map(|b| correction(b, extra)).collect();
    let mut out: Vec<u8> = (0..=short).flat_map(|i| blocks.iter().filter_map(move |b| b.get(i).copied())).collect();
    out.extend((0..extra).flat_map(|i| fixes.iter().map(move |f| f[i])));
    Some((version, out))
}

impl Code {
    pub fn new(text: &str) -> Option<Self> {
        let (version, bytes) = bytes(text.as_bytes())?;
        let mut code = Self::frame(version);
        code.fill(&bytes);
        (0..8).map(|mask| code.masked(mask)).min_by_key(Self::ugly)
    }

    pub fn at(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.wide + x]
    }

    fn set(&mut self, x: i32, y: i32, dark: bool) {
        let wide = self.wide as i32;
        if (0..wide).contains(&x) && (0..wide).contains(&y) {
            let i = (y * wide + x) as usize;
            (self.dark[i], self.fixed[i]) = (dark, true);
        }
    }

    /// What every code of a version has in common.
    fn frame(version: usize) -> Self {
        let wide = 17 + 4 * version;
        let mut code = Self { wide, dark: vec![false; wide * wide], fixed: vec![false; wide * wide] };
        let last = wide as i32 - 1;
        for i in 0..=last {
            code.set(i, 6, i % 2 == 0);
            code.set(6, i, i % 2 == 0);
        }
        for (x, y) in [(3, 3), (last - 3, 3), (3, last - 3)] {
            for (dx, dy) in (-4..=4).flat_map(|dy| (-4..=4).map(move |dx| (dx, dy))) {
                code.set(x + dx, y + dy, !matches!(i32::max(dx.abs(), dy.abs()), 2 | 4));
            }
        }
        let spots = SIZES[version - 1].3;
        for (x, y) in spots.iter().flat_map(|y| spots.iter().map(move |x| (*x, *y))) {
            if (x == 6 && (y == 6 || y == last - 6)) || (x == last - 6 && y == 6) {
                continue;
            }
            for (dx, dy) in (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| (dx, dy))) {
                code.set(x + dx, y + dy, i32::max(dx.abs(), dy.abs()) != 1);
            }
        }
        if version >= 7 {
            let rest = (0..12).fold(version as u32, |rest, _| (rest << 1) ^ ((rest >> 11) * 0x1f25));
            let all = (version as u32) << 12 | rest;
            for i in 0..18 {
                let (a, b, dark) = (last - 10 + i % 3, i / 3, all >> i & 1 == 1);
                code.set(a, b, dark);
                code.set(b, a, dark);
            }
        }
        code.stamp(0);
        code
    }

    /// Writes down the level and the mask, twice.
    fn stamp(&mut self, mask: u32) {
        // Level M is 00, so only the mask is left.
        let rest = (0..10).fold(mask, |rest, _| (rest << 1) ^ ((rest >> 9) * 0x537));
        let all = (mask << 10 | rest) ^ 0x5412;
        let last = self.wide as i32 - 1;
        for i in 0..15 {
            let dark = all >> i & 1 == 1;
            let (x, y) = match i {
                0..=5 => (8, i),
                6 => (8, 7),
                7 => (8, 8),
                8 => (7, 8),
                _ => (14 - i, 8),
            };
            self.set(x, y, dark);
            if i < 8 { self.set(last - i, 8, dark) } else { self.set(8, last - 14 + i, dark) }
        }
        self.set(8, last - 7, true);
    }

    /// Lays the bits in pairs of columns, up and down, from the right.
    fn fill(&mut self, bytes: &[u8]) {
        let mut bits = bytes.iter().flat_map(|b| (0..8).rev().map(move |i| b >> i & 1 == 1));
        let columns = (0..self.wide).rev().step_by(2).map(|right| if right <= 6 { right.saturating_sub(1) } else { right });
        for (n, right) in columns.take_while(|right| *right > 0).enumerate() {
            for down in 0..self.wide {
                let y = if n % 2 == 0 { self.wide - 1 - down } else { down };
                for x in [right, right - 1] {
                    let i = y * self.wide + x;
                    if !self.fixed[i] {
                        self.dark[i] = bits.next().unwrap_or(false);
                    }
                }
            }
        }
    }

    fn masked(&self, mask: u32) -> Self {
        let mut code = self.clone();
        for i in (0..self.dark.len()).filter(|i| !self.fixed[*i]) {
            let (x, y) = (i % self.wide, i / self.wide);
            let turn = match mask {
                0 => (x + y) % 2,
                1 => y % 2,
                2 => x % 3,
                3 => (x + y) % 3,
                4 => (x / 3 + y / 2) % 2,
                5 => x * y % 2 + x * y % 3,
                6 => (x * y % 2 + x * y % 3) % 2,
                _ => ((x + y) % 2 + x * y % 3) % 2,
            };
            code.dark[i] ^= turn == 0;
        }
        code.stamp(mask);
        code
    }

    /// How hard it is to read: long runs, blocks, what looks like a corner, and too much of one color.
    fn ugly(&self) -> usize {
        let wide = self.wide;
        let mut sum = 0;
        for down in [false, true] {
            for a in 0..wide {
                let line: Vec<bool> = (0..wide).map(|b| if down { self.at(a, b) } else { self.at(b, a) }).collect();
                sum += line.chunk_by(|a, b| a == b).filter(|run| run.len() >= 5).map(|run| run.len() - 2).sum::<usize>();
                let corner = [true, false, true, true, true, false, true];
                let light = |from: usize, to: usize| line.get(from..to).is_some_and(|part| part.iter().all(|dark| !dark));
                sum += 40 * (0..wide - 6).filter(|i| line[*i..i + 7] == corner && (light(i + 7, i + 11) || *i >= 4 && light(i - 4, *i))).count();
            }
        }
        for (x, y) in (1..wide).flat_map(|y| (1..wide).map(move |x| (x, y))) {
            let one = self.at(x, y);
            sum += 3 * usize::from(self.at(x - 1, y) == one && self.at(x, y - 1) == one && self.at(x - 1, y - 1) == one);
        }
        let dark = self.dark.iter().filter(|d| **d).count();
        sum + (dark * 20).abs_diff(wide * wide * 10) / (wide * wide) * 10
    }
}

#[cfg(test)]
mod tests {
    use super::{Code, bytes, correction};

    fn picture(code: &Code) -> Vec<String> {
        (0..code.wide).map(|y| (0..code.wide).map(|x| if code.at(x, y) { '#' } else { '.' }).collect()).collect()
    }

    /// Reads the level and mask, and the version, back from where a camera looks for them.
    fn stamped(code: &Code) -> (u32, u32) {
        let near = [(0, 8), (1, 8), (2, 8), (3, 8), (4, 8), (5, 8), (7, 8), (8, 8), (8, 7), (8, 5), (8, 4), (8, 3), (8, 2), (8, 1), (8, 0)];
        let format = near.iter().fold(0, |all, (x, y)| all << 1 | u32::from(code.at(*x, *y)));
        let version = (0..18).rev().fold(0, |all, i| all << 1 | u32::from(code.at(code.wide - 11 + i % 3, i / 3)));
        (format, version)
    }

    #[test]
    fn corrects_like_the_standard() {
        // The worked example of the standard: "01234567" at 1-M, and "HELLO WORLD" at 1-M.
        assert_eq!(correction(&[0x10, 0x20, 0x0c, 0x56, 0x61, 0x80, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11], 10), [0xa5, 0x24, 0xd4, 0xc1, 0xed, 0x36, 0xc7, 0x87, 0x2c, 0x55]);
        assert_eq!(correction(&[32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17], 10), [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]);
    }

    #[test]
    fn writes_down_level_mask_and_version_like_the_standard() {
        let masks = [0b101010000010010, 0b101000100100101, 0b101111001111100, 0b101101101001011, 0b100010111111001, 0b100000011001110, 0b100111110010111, 0b100101010100000];
        let frame = Code::frame(7);
        masks.iter().enumerate().for_each(|(mask, format)| assert_eq!(stamped(&frame.masked(mask as u32)), (*format, 0b000111110010010100)));
        assert_eq!(stamped(&Code::frame(10)).1, 0b001010010011010011);
    }

    #[test]
    fn takes_the_smallest_that_fits() {
        let version = |n: usize| bytes(&vec![b'a'; n]).map(|(version, all)| (version, all.len()));
        assert_eq!([version(14), version(15), version(122), version(123), version(213)], [Some((1, 26)), Some((2, 44)), Some((7, 196)), Some((8, 242)), Some((10, 346))]);
        assert_eq!(version(214), None);
        assert_eq!(bytes(b"a").unwrap().1[..5], [0x40, 0x16, 0x10, 0xec, 0x11]);
    }

    #[test]
    fn has_its_corners_and_all_its_room_is_used() {
        for n in [1, 40, 100, 200] {
            let code = Code::new(&"x".repeat(n)).unwrap();
            let rows = picture(&code);
            assert!(rows[0].starts_with("#######.") && rows[0].ends_with(".#######") && rows[code.wide - 1].starts_with("#######."));
            assert!(rows[6][8..].starts_with("#.#") && code.at(8, code.wide - 8));
            let (version, all) = bytes("x".repeat(n).as_bytes()).unwrap();
            let free = Code::frame(version).fixed.iter().filter(|f| !**f).count();
            assert!((all.len() * 8..all.len() * 8 + 8).contains(&free), "{version}: {free}");
        }
    }
}
