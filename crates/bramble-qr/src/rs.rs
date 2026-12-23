//! Reed-Solomon error correction over GF(256) with the field polynomial `x^8 + x^4 + x^3 + x^2 + 1`
//! (section 7.5.2 of the standard): a block's error correction codewords, the remainder of its
//! data over the generator polynomial whose roots are `α^0` to `α^(n-1)`.

/// The product of `a` and `b` in GF(256), modulo `0x11D`.
pub(crate) fn mul(mut a: u8, mut b: u8) -> u8 {
    let mut r = 0u8;
    while b != 0 {
        if b & 1 != 0 {
            r ^= a;
        }
        let high = a & 0x80 != 0;
        a <<= 1;
        if high {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    r
}

/// The error correction codewords of `data`, as many as `out` is long (at most 30).
pub(crate) fn remainder(data: &[u8], out: &mut [u8]) {
    let n = out.len().min(30);
    // The generator's coefficients, the highest first and its leading 1 left out.
    let mut generator = [0u8; 30];
    let generator = &mut generator[..n];
    if let Some(last) = generator.last_mut() {
        *last = 1;
    }
    let mut root = 1u8;
    for _ in 0..n {
        for j in 0..n {
            generator[j] = mul(generator[j], root);
            if j + 1 < n {
                generator[j] ^= generator[j + 1];
            }
        }
        root = mul(root, 2);
    }
    out.fill(0);
    let out = &mut out[..n];
    for &b in data {
        let factor = b ^ out.first().copied().unwrap_or(0);
        out.copy_within(1.., 0);
        if let Some(last) = out.last_mut() {
            *last = 0;
        }
        for (o, &g) in out.iter_mut().zip(generator.iter()) {
            *o ^= mul(g, factor);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_standards_worked_example() {
        // Annex I of the standard: "01234567" at 1-M, its 16 data codewords and their 10 error
        // correction codewords.
        let data = [
            0b00010000, 0b00100000, 0b00001100, 0b01010110, 0b01100001, 0b10000000, 0b11101100,
            0b00010001, 0b11101100, 0b00010001, 0b11101100, 0b00010001, 0b11101100, 0b00010001,
            0b11101100, 0b00010001,
        ];
        let want = [
            0b10100101, 0b00100100, 0b11010100, 0b11000001, 0b11101101, 0b00110110, 0b11000111,
            0b10000111, 0b00101100, 0b01010101,
        ];
        let mut out = [0u8; 10];
        remainder(&data, &mut out);
        assert_eq!(out, want);
    }
}
