//! Pure-Rust ISO/IEC 18004 QR Code encoder (Byte mode, EC Level L, Versions 1–15).
//! Zero external dependencies — renders crisply via Iced Canvas.

#[derive(Debug, Clone)]
pub struct QrMatrix {
    pub size: usize,
    /// Row-major `size * size` booleans (`true` = dark module).
    pub modules: Vec<bool>,
}

impl QrMatrix {
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }
}

struct VersionSpec {
    version: usize,
    g1_blocks: usize,
    g1_data: usize,
    g2_blocks: usize,
    g2_data: usize,
    ec_per_block: usize,
    align: &'static [usize],
}

const SPECS: &[VersionSpec] = &[
    VersionSpec { version: 1,  g1_blocks: 1, g1_data: 19,  g2_blocks: 0, g2_data: 0,   ec_per_block: 7,  align: &[] },
    VersionSpec { version: 2,  g1_blocks: 1, g1_data: 34,  g2_blocks: 0, g2_data: 0,   ec_per_block: 10, align: &[6, 18] },
    VersionSpec { version: 3,  g1_blocks: 1, g1_data: 55,  g2_blocks: 0, g2_data: 0,   ec_per_block: 15, align: &[6, 22] },
    VersionSpec { version: 4,  g1_blocks: 1, g1_data: 80,  g2_blocks: 0, g2_data: 0,   ec_per_block: 20, align: &[6, 26] },
    VersionSpec { version: 5,  g1_blocks: 1, g1_data: 108, g2_blocks: 0, g2_data: 0,   ec_per_block: 26, align: &[6, 30] },
    VersionSpec { version: 6,  g1_blocks: 2, g1_data: 68,  g2_blocks: 0, g2_data: 0,   ec_per_block: 18, align: &[6, 34] },
    VersionSpec { version: 7,  g1_blocks: 2, g1_data: 78,  g2_blocks: 0, g2_data: 0,   ec_per_block: 20, align: &[6, 22, 38] },
    VersionSpec { version: 8,  g1_blocks: 2, g1_data: 97,  g2_blocks: 0, g2_data: 0,   ec_per_block: 24, align: &[6, 24, 42] },
    VersionSpec { version: 9,  g1_blocks: 2, g1_data: 116, g2_blocks: 0, g2_data: 0,   ec_per_block: 30, align: &[6, 26, 46] },
    VersionSpec { version: 10, g1_blocks: 2, g1_data: 68,  g2_blocks: 2, g2_data: 69,  ec_per_block: 18, align: &[6, 28, 50] },
    VersionSpec { version: 11, g1_blocks: 4, g1_data: 81,  g2_blocks: 0, g2_data: 0,   ec_per_block: 20, align: &[6, 30, 54] },
    VersionSpec { version: 12, g1_blocks: 2, g1_data: 92,  g2_blocks: 2, g2_data: 93,  ec_per_block: 24, align: &[6, 32, 58] },
    VersionSpec { version: 13, g1_blocks: 4, g1_data: 107, g2_blocks: 0, g2_data: 0,   ec_per_block: 26, align: &[6, 34, 62] },
    VersionSpec { version: 14, g1_blocks: 3, g1_data: 115, g2_blocks: 1, g2_data: 116, ec_per_block: 30, align: &[6, 26, 46, 66] },
    VersionSpec { version: 15, g1_blocks: 5, g1_data: 87,  g2_blocks: 1, g2_data: 88,  ec_per_block: 22, align: &[6, 26, 48, 70] },
];

pub fn encode(text: &str) -> Option<QrMatrix> {
    let data = text.as_bytes();
    let spec = SPECS.iter().find(|s| {
        let total_data = s.g1_blocks * s.g1_data + s.g2_blocks * s.g2_data;
        let cc_bits = if s.version <= 9 { 8 } else { 16 };
        let needed_bits = 4 + cc_bits + data.len() * 8;
        needed_bits <= total_data * 8
    })?;

    let total_data = spec.g1_blocks * spec.g1_data + spec.g2_blocks * spec.g2_data;
    let mut bits: Vec<bool> = Vec::with_capacity(total_data * 8);

    // Byte mode indicator: 0100
    push_bits(&mut bits, 0b0100, 4);
    let cc_bits = if spec.version <= 9 { 8 } else { 16 };
    push_bits(&mut bits, data.len() as u32, cc_bits);
    for &b in data {
        push_bits(&mut bits, b as u32, 8);
    }

    // Terminator (up to 4 zero bits)
    let rem = (total_data * 8).saturating_sub(bits.len());
    push_bits(&mut bits, 0, rem.min(4));
    while bits.len() % 8 != 0 {
        bits.push(false);
    }

    // Convert to codewords and pad with 0xEC, 0x11
    let mut data_cw: Vec<u8> = Vec::with_capacity(total_data);
    for chunk in bits.chunks(8) {
        let mut byte = 0u8;
        for &b in chunk {
            byte = (byte << 1) | u8::from(b);
        }
        data_cw.push(byte);
    }
    let pad_bytes = [0xECu8, 0x11u8];
    let mut pad_idx = 0;
    while data_cw.len() < total_data {
        data_cw.push(pad_bytes[pad_idx & 1]);
        pad_idx += 1;
    }

    // Split into blocks and compute Reed-Solomon EC codewords
    let mut blocks: Vec<(Vec<u8>, Vec<u8>)> = Vec::with_capacity(spec.g1_blocks + spec.g2_blocks);
    let mut offset = 0;
    for _ in 0..spec.g1_blocks {
        let d = data_cw[offset..offset + spec.g1_data].to_vec();
        let ec = rs_compute(&d, spec.ec_per_block);
        blocks.push((d, ec));
        offset += spec.g1_data;
    }
    for _ in 0..spec.g2_blocks {
        let d = data_cw[offset..offset + spec.g2_data].to_vec();
        let ec = rs_compute(&d, spec.ec_per_block);
        blocks.push((d, ec));
        offset += spec.g2_data;
    }

    // Interleave data codewords, then EC codewords
    let max_data = spec.g1_data.max(spec.g2_data);
    let mut final_cw = Vec::with_capacity(total_data + (spec.g1_blocks + spec.g2_blocks) * spec.ec_per_block);
    for i in 0..max_data {
        for (d, _) in &blocks {
            if i < d.len() {
                final_cw.push(d[i]);
            }
        }
    }
    for i in 0..spec.ec_per_block {
        for (_, ec) in &blocks {
            final_cw.push(ec[i]);
        }
    }

    // Build function-pattern grid
    let size = 17 + 4 * spec.version;
    let mut base = vec![false; size * size];
    let mut is_func = vec![false; size * size];

    draw_finder(&mut base, &mut is_func, size, 0, 0);
    draw_finder(&mut base, &mut is_func, size, size - 7, 0);
    draw_finder(&mut base, &mut is_func, size, 0, size - 7);

    // Timing patterns
    for i in 8..size - 8 {
        let dark = i % 2 == 0;
        set_func(&mut base, &mut is_func, size, i, 6, dark);
        set_func(&mut base, &mut is_func, size, 6, i, dark);
    }

    // Alignment patterns
    for &cy in spec.align {
        for &cx in spec.align {
            if (cx <= 8 && cy <= 8)
                || (cx >= size - 9 && cy <= 8)
                || (cx <= 8 && cy >= size - 9)
            {
                continue;
            }
            draw_alignment(&mut base, &mut is_func, size, cx, cy);
        }
    }

    // Reserve format info areas & dark module
    for i in 0..9 {
        if i != 6 {
            set_func(&mut base, &mut is_func, size, 8, i, false);
            set_func(&mut base, &mut is_func, size, i, 8, false);
        }
    }
    for i in 0..8 {
        set_func(&mut base, &mut is_func, size, size - 1 - i, 8, false);
        set_func(&mut base, &mut is_func, size, 8, size - 1 - i, false);
    }
    set_func(&mut base, &mut is_func, size, 8, size - 8, true);

    // Version info for v >= 7
    if spec.version >= 7 {
        draw_version(&mut base, &mut is_func, size, spec.version);
    }

    // Place data bits in zigzag order
    let mut bit_idx = 0usize;
    let total_bits = final_cw.len() * 8;
    let mut upward = true;
    let mut right = size as isize - 1;
    while right >= 1 {
        if right == 6 {
            right -= 1;
        }
        for step in 0..size {
            let y = if upward { size - 1 - step } else { step };
            for dx in 0..2 {
                let x = (right - dx) as usize;
                if !is_func[y * size + x] {
                    let dark = if bit_idx < total_bits {
                        ((final_cw[bit_idx >> 3] >> (7 - (bit_idx & 7))) & 1) != 0
                    } else {
                        false
                    };
                    base[y * size + x] = dark;
                    bit_idx += 1;
                }
            }
        }
        upward = !upward;
        right -= 2;
    }

    // Evaluate all 8 masks and pick the lowest-penalty one
    let mut best_modules = base.clone();
    let mut best_penalty = u32::MAX;
    for mask in 0u8..8 {
        let mut candidate = base.clone();
        for y in 0..size {
            for x in 0..size {
                if !is_func[y * size + x] && mask_bit(mask, x, y) {
                    candidate[y * size + x] = !candidate[y * size + x];
                }
            }
        }
        draw_format(&mut candidate, size, mask);
        let pen = penalty(&candidate, size);
        if pen < best_penalty {
            best_penalty = pen;
            best_modules = candidate;
        }
    }

    Some(QrMatrix {
        size,
        modules: best_modules,
    })
}

fn push_bits(out: &mut Vec<bool>, val: u32, len: usize) {
    for i in (0..len).rev() {
        out.push(((val >> i) & 1) != 0);
    }
}

fn set_func(grid: &mut [bool], is_func: &mut [bool], size: usize, x: usize, y: usize, dark: bool) {
    grid[y * size + x] = dark;
    is_func[y * size + x] = true;
}

fn draw_finder(grid: &mut [bool], is_func: &mut [bool], size: usize, ox: usize, oy: usize) {
    for dy in -1isize..=7 {
        for dx in -1isize..=7 {
            let x = ox as isize + dx;
            let y = oy as isize + dy;
            if x < 0 || y < 0 || x >= size as isize || y >= size as isize {
                continue;
            }
            let dark = if dx < 0 || dy < 0 || dx > 6 || dy > 6 {
                false
            } else {
                dx == 0 || dx == 6 || dy == 0 || dy == 6 || (dx >= 2 && dx <= 4 && dy >= 2 && dy <= 4)
            };
            set_func(grid, is_func, size, x as usize, y as usize, dark);
        }
    }
}

fn draw_alignment(grid: &mut [bool], is_func: &mut [bool], size: usize, cx: usize, cy: usize) {
    for dy in -2isize..=2 {
        for dx in -2isize..=2 {
            let dark = dx.abs().max(dy.abs()) != 1;
            set_func(
                grid,
                is_func,
                size,
                (cx as isize + dx) as usize,
                (cy as isize + dy) as usize,
                dark,
            );
        }
    }
}

fn draw_version(grid: &mut [bool], is_func: &mut [bool], size: usize, version: usize) {
    let mut rem = version as u32;
    for _ in 0..12 {
        rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
    }
    let bits = ((version as u32) << 12) | rem;
    for i in 0..18 {
        let dark = ((bits >> i) & 1) != 0;
        let a = size - 11 + (i % 3);
        let b = i / 3;
        set_func(grid, is_func, size, a, b, dark);
        set_func(grid, is_func, size, b, a, dark);
    }
}

fn draw_format(grid: &mut [bool], size: usize, mask: u8) {
    // EC level L = 01
    let data = (0b01u32 << 3) | (mask as u32);
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    let bits = ((data << 10) | rem) ^ 0x5412;

    for i in 0..=5 {
        grid[i * size + 8] = ((bits >> i) & 1) != 0;
    }
    grid[7 * size + 8] = ((bits >> 6) & 1) != 0;
    grid[8 * size + 8] = ((bits >> 7) & 1) != 0;
    grid[8 * size + 7] = ((bits >> 8) & 1) != 0;
    for i in 9..15 {
        grid[8 * size + (14 - i)] = ((bits >> i) & 1) != 0;
    }

    for i in 0..8 {
        grid[8 * size + (size - 1 - i)] = ((bits >> i) & 1) != 0;
    }
    for i in 8..15 {
        grid[(size - 15 + i) * size + 8] = ((bits >> i) & 1) != 0;
    }
}

fn mask_bit(mask: u8, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y) % 2 == 0,
        1 => y % 2 == 0,
        2 => x % 3 == 0,
        3 => (x + y) % 3 == 0,
        4 => ((y / 2) + (x / 3)) % 2 == 0,
        5 => ((x * y) % 2 + (x * y) % 3) == 0,
        6 => (((x * y) % 2 + (x * y) % 3) % 2) == 0,
        _ => (((x + y) % 2 + (x * y) % 3) % 2) == 0,
    }
}

fn penalty(grid: &[bool], size: usize) -> u32 {
    let mut score = 0u32;
    // Rule 1: horizontal & vertical runs >= 5
    for y in 0..size {
        let mut run_color = grid[y * size];
        let mut run_len = 1u32;
        for x in 1..size {
            if grid[y * size + x] == run_color {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    score += 3 + (run_len - 5);
                }
                run_color = grid[y * size + x];
                run_len = 1;
            }
        }
        if run_len >= 5 {
            score += 3 + (run_len - 5);
        }
    }
    for x in 0..size {
        let mut run_color = grid[x];
        let mut run_len = 1u32;
        for y in 1..size {
            if grid[y * size + x] == run_color {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    score += 3 + (run_len - 5);
                }
                run_color = grid[y * size + x];
                run_len = 1;
            }
        }
        if run_len >= 5 {
            score += 3 + (run_len - 5);
        }
    }
    // Rule 2: 2x2 blocks
    for y in 0..size - 1 {
        for x in 0..size - 1 {
            let c = grid[y * size + x];
            if grid[y * size + x + 1] == c
                && grid[(y + 1) * size + x] == c
                && grid[(y + 1) * size + x + 1] == c
            {
                score += 3;
            }
        }
    }
    // Rule 4: dark/light balance
    let dark = grid.iter().filter(|&&b| b).count() as i32;
    let total = (size * size) as i32;
    let k = ((dark * 20 - total * 10).abs() + total - 1) / total - 1;
    if k > 0 {
        score += (k as u32) * 10;
    }
    score
}

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut r = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            r ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    r
}

fn rs_compute(data: &[u8], ec_len: usize) -> Vec<u8> {
    let mut gen = vec![0u8; ec_len];
    gen[ec_len - 1] = 1;
    let mut root = 1u8;
    for _ in 0..ec_len {
        for j in 0..ec_len {
            gen[j] = gf_mul(gen[j], root);
            if j + 1 < ec_len {
                gen[j] ^= gen[j + 1];
            }
        }
        root = gf_mul(root, 2);
    }

    let mut rem = vec![0u8; ec_len];
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        rem[ec_len - 1] = 0;
        for j in 0..ec_len {
            rem[j] ^= gf_mul(gen[j], factor);
        }
    }
    rem
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_subscription_url_cleanly() {
        let qr = encode("https://sub.example.com/api/v1/client/subscribe?token=abc123xyz").unwrap();
        assert!(qr.size >= 29);
        // Top-left finder pattern corners must be dark
        assert!(qr.get(0, 0));
        assert!(qr.get(6, 0));
        assert!(qr.get(0, 6));
        assert!(qr.get(3, 3));
        assert!(!qr.get(1, 1));
    }
}
