/// A float as Python's `repr` writes it: the shortest digits that read back as the same number, in plain notation
/// from 1e-4 up to 1e16 (always with a decimal point), and in exponent notation outside that (`1e-05`, `1e+16`).
pub fn float_repr(f: f64) -> String {
    if f.is_nan() {
        return "nan".to_owned();
    }
    if f.is_infinite() {
        return if f > 0.0 { "inf" } else { "-inf" }.to_owned();
    }
    if f == 0.0 {
        return if f.is_sign_negative() { "-0.0" } else { "0.0" }.to_owned();
    }
    // Rust's own `{:e}` gives the same shortest digits; only the layout differs.
    let scientific = format!("{f:e}");
    let (mantissa, exponent) = scientific.split_once('e').expect("{:e} always has an exponent");
    let exponent: i32 = exponent.parse().expect("{:e} exponents are integers");
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let sign = if f < 0.0 { "-" } else { "" };
    if (-4..16).contains(&exponent) {
        let point = exponent + 1;
        if point <= 0 {
            format!("{sign}0.{}{digits}", "0".repeat(point.unsigned_abs() as usize))
        } else {
            let point = point as usize;
            if point >= digits.len() {
                format!("{sign}{digits}{}.0", "0".repeat(point - digits.len()))
            } else {
                format!("{sign}{}.{}", &digits[..point], &digits[point..])
            }
        }
    } else {
        let (first, rest) = digits.split_at(1);
        let mantissa = if rest.is_empty() { first.to_owned() } else { format!("{first}.{rest}") };
        let exp_sign = if exponent < 0 { '-' } else { '+' };
        format!("{sign}{mantissa}e{exp_sign}{:02}", exponent.unsigned_abs())
    }
}

/// `%g`, as Python formats a float with it: six significant digits, no trailing zeros.
pub fn py_g(x: f64) -> String {
    if x == 0.0 {
        return "0".to_owned();
    }
    let exponent = x.abs().log10().floor() as i32;
    let rounded = format!("{x:.5e}");
    let exponent = rounded.split('e').nth(1).and_then(|e| e.parse::<i32>().ok()).unwrap_or(exponent);
    if !(-4..6).contains(&exponent) {
        let (mantissa, _) = rounded.split_once('e').unwrap_or((&rounded, ""));
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        return format!("{mantissa}e{}{:02}", if exponent < 0 { '-' } else { '+' }, exponent.abs());
    }
    let decimals = (5 - exponent).max(0) as usize;
    let fixed = format!("{x:.decimals$}");
    if fixed.contains('.') { fixed.trim_end_matches('0').trim_end_matches('.').to_owned() } else { fixed }
}

/// Python's `round(x, digits)`: the nearest number with that many decimals, from the exact binary value, ties to even.
pub fn py_round(x: f64, digits: usize) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{x:.digits$}").parse().expect("a formatted float parses")
}

#[cfg(test)]
mod tests {
    use super::{float_repr, py_g, py_round};

    /// (bits of x, digits, bits of round(x, digits)) from Python 3.14.
    #[allow(clippy::unreadable_literal)]
    const ROUNDED: &[(u64, usize, u64)] = &[
        (0x3fc0000000000000, 1, 0x3fb999999999999a),
        (0x3fc0000000000000, 2, 0x3fbeb851eb851eb8),
        (0x3fd8000000000000, 1, 0x3fd999999999999a),
        (0x3fd8000000000000, 2, 0x3fd851eb851eb852),
        (0x4005666666666666, 1, 0x400599999999999a),
        (0x4005666666666666, 2, 0x40055c28f5c28f5c),
        (0x3ff0147ae147ae14, 1, 0x3ff0000000000000),
        (0x3ff0147ae147ae14, 2, 0x3ff0000000000000),
        (0x0000000000000000, 1, 0x0000000000000000),
        (0x0000000000000000, 2, 0x0000000000000000),
        (0xbfc0000000000000, 1, 0xbfb999999999999a),
        (0xbfc0000000000000, 2, 0xbfbeb851eb851eb8),
        (0xbf1a36e2eb1c432d, 1, 0x8000000000000000),
        (0xbf1a36e2eb1c432d, 2, 0x8000000000000000),
        (0x3ffe28f5c28f5c29, 1, 0x3ffe666666666666),
        (0x3ffe28f5c28f5c29, 2, 0x3ffe3d70a3d70a3d),
        (0x3ffe4e4e4e4e4e4e, 1, 0x3ffe666666666666),
        (0x3ffe4e4e4e4e4e4e, 2, 0x3ffe3d70a3d70a3d),
        (0x400d0a0dcd7c8ca1, 1, 0x400ccccccccccccd),
        (0x400d0a0dcd7c8ca1, 2, 0x400d0a3d70a3d70a),
        (0x3fe0000000000000, 1, 0x3fe0000000000000),
        (0x3fe0000000000000, 2, 0x3fe0000000000000),
        (0x4004000000000000, 1, 0x4004000000000000),
        (0x4004000000000000, 2, 0x4004000000000000),
        (0x3e112e0be826d695, 1, 0x0000000000000000),
        (0x3e112e0be826d695, 2, 0x0000000000000000),
        (0x405edd1eb851eb85, 1, 0x405ee00000000000),
        (0x405edd1eb851eb85, 2, 0x405edccccccccccd),
        (0x3fa70a3d70a3d70a, 1, 0x0000000000000000),
        (0x3fa70a3d70a3d70a, 2, 0x3fa47ae147ae147b),
        (0x3fac28f5c28f5c29, 1, 0x3fb999999999999a),
        (0x3fac28f5c28f5c29, 2, 0x3faeb851eb851eb8),
        (0x3fee759ff97b7508, 1, 0x3ff0000000000000),
        (0x3fee759ff97b7508, 2, 0x3fee666666666666),
        (0x40016a5368858d8d, 1, 0x400199999999999a),
        (0x40016a5368858d8d, 2, 0x400170a3d70a3d71),
        (0x3ff7ad586f53dade, 1, 0x3ff8000000000000),
        (0x3ff7ad586f53dade, 2, 0x3ff7ae147ae147ae),
        (0x400353501de56e4a, 1, 0x4003333333333333),
        (0x400353501de56e4a, 2, 0x40035c28f5c28f5c),
        (0x400405e69652cae3, 1, 0x4004000000000000),
        (0x400405e69652cae3, 2, 0x4004000000000000),
        (0x3fd0c67fd3611240, 1, 0x3fd3333333333333),
        (0x3fd0c67fd3611240, 2, 0x3fd0a3d70a3d70a4),
        (0x3faaf7d1e8a85280, 1, 0x3fb999999999999a),
        (0x3faaf7d1e8a85280, 2, 0x3fa999999999999a),
        (0x400acc8bf5e07e71, 1, 0x400a666666666666),
        (0x400acc8bf5e07e71, 2, 0x400acccccccccccd),
        (0x3ff09941946801c6, 1, 0x3ff0000000000000),
        (0x3ff09941946801c6, 2, 0x3ff0a3d70a3d70a4),
        (0x3fedfe8e93116240, 1, 0x3feccccccccccccd),
        (0x3fedfe8e93116240, 2, 0x3fee147ae147ae14),
        (0x400fdc528ede5c0e, 1, 0x4010000000000000),
        (0x400fdc528ede5c0e, 2, 0x400fd70a3d70a3d7),
        (0x3ffe18cc1c53ea1c, 1, 0x3ffe666666666666),
        (0x3ffe18cc1c53ea1c, 2, 0x3ffe147ae147ae14),
        (0x400ac44ace32d283, 1, 0x400a666666666666),
        (0x400ac44ace32d283, 2, 0x400acccccccccccd),
        (0x3ffe7c922b2d54e4, 1, 0x3ffe666666666666),
        (0x3ffe7c922b2d54e4, 2, 0x3ffe8f5c28f5c28f),
        (0x4004733f0771afc7, 1, 0x4004cccccccccccd),
        (0x4004733f0771afc7, 2, 0x40047ae147ae147b),
        (0x3fe3476623b5f3d8, 1, 0x3fe3333333333333),
        (0x3fe3476623b5f3d8, 2, 0x3fe3333333333333),
        (0x400450c74c9b42e5, 1, 0x4004000000000000),
        (0x400450c74c9b42e5, 2, 0x400451eb851eb852),
        (0x400bc706f3b40e36, 1, 0x400c000000000000),
        (0x400bc706f3b40e36, 2, 0x400bc28f5c28f5c3),
        (0x4000bde6858f4b92, 1, 0x4000cccccccccccd),
        (0x4000bde6858f4b92, 2, 0x4000b851eb851eb8),
        (0x4007b855d00f82a0, 1, 0x4008000000000000),
        (0x4007b855d00f82a0, 2, 0x4007c28f5c28f5c3),
        (0x40057c33eb1be368, 1, 0x400599999999999a),
        (0x40057c33eb1be368, 2, 0x4005851eb851eb85),
        (0x3fd0645d4519cde0, 1, 0x3fd3333333333333),
        (0x3fd0645d4519cde0, 2, 0x3fd0a3d70a3d70a4),
        (0x4008436c13d47a1c, 1, 0x4008000000000000),
        (0x4008436c13d47a1c, 2, 0x40083d70a3d70a3d),
        (0x4002ea49ac2bd0e3, 1, 0x4003333333333333),
        (0x4002ea49ac2bd0e3, 2, 0x4002e147ae147ae1),
        (0x3ff347f8263d98be, 1, 0x3ff3333333333333),
        (0x3ff347f8263d98be, 2, 0x3ff35c28f5c28f5c),
        (0x3fbfc18b696ac220, 1, 0x3fb999999999999a),
        (0x3fbfc18b696ac220, 2, 0x3fbeb851eb851eb8),
        (0x400bb2662d13e5e5, 1, 0x400c000000000000),
        (0x400bb2662d13e5e5, 2, 0x400bae147ae147ae),
        (0x3ffe418564c20c08, 1, 0x3ffe666666666666),
        (0x3ffe418564c20c08, 2, 0x3ffe3d70a3d70a3d),
        (0x4007009b07ae3d89, 1, 0x4007333333333333),
        (0x4007009b07ae3d89, 2, 0x40070a3d70a3d70a),
        (0x400c1f3c058ce943, 1, 0x400c000000000000),
        (0x400c1f3c058ce943, 2, 0x400c28f5c28f5c29),
        (0x4006da2613270601, 1, 0x4007333333333333),
        (0x4006da2613270601, 2, 0x4006e147ae147ae1),
        (0x400d79a3e9b52e6b, 1, 0x400d99999999999a),
        (0x400d79a3e9b52e6b, 2, 0x400d70a3d70a3d71),
        (0x3ff9471495d333b4, 1, 0x3ff999999999999a),
        (0x3ff9471495d333b4, 2, 0x3ff947ae147ae148),
        (0x4009a10b6e4ec168, 1, 0x400999999999999a),
        (0x4009a10b6e4ec168, 2, 0x400999999999999a),
        (0x3ffc74abdfb676c8, 1, 0x3ffccccccccccccd),
        (0x3ffc74abdfb676c8, 2, 0x3ffc7ae147ae147b),
        (0x400df05390895e62, 1, 0x400d99999999999a),
        (0x400df05390895e62, 2, 0x400deb851eb851ec),
        (0x400c1facf9764ac9, 1, 0x400c000000000000),
        (0x400c1facf9764ac9, 2, 0x400c28f5c28f5c29),
        (0x3fd8f2c40125fbb8, 1, 0x3fd999999999999a),
        (0x3fd8f2c40125fbb8, 2, 0x3fd8f5c28f5c28f6),
        (0x3fe1676d77eb0adc, 1, 0x3fe0000000000000),
        (0x3fe1676d77eb0adc, 2, 0x3fe147ae147ae148),
        (0x3febc63a6420b0e8, 1, 0x3feccccccccccccd),
        (0x3febc63a6420b0e8, 2, 0x3febd70a3d70a3d7),
        (0x400ee5369ab02b93, 1, 0x400f333333333333),
        (0x400ee5369ab02b93, 2, 0x400ee147ae147ae1),
        (0x3ffbea13763b55fa, 1, 0x3ffb333333333333),
        (0x3ffbea13763b55fa, 2, 0x3ffbd70a3d70a3d7),
        (0x40040d80b76bc041, 1, 0x4004000000000000),
        (0x40040d80b76bc041, 2, 0x4004147ae147ae14),
        (0x3ff34403635e831c, 1, 0x3ff3333333333333),
        (0x3ff34403635e831c, 2, 0x3ff3333333333333),
        (0x40003b55a3557b06, 1, 0x4000000000000000),
        (0x40003b55a3557b06, 2, 0x40003d70a3d70a3d),
        (0x3ff8b2086497993a, 1, 0x3ff8000000000000),
        (0x3ff8b2086497993a, 2, 0x3ff8a3d70a3d70a4),
        (0x3ff675514445d7d6, 1, 0x3ff6666666666666),
        (0x3ff675514445d7d6, 2, 0x3ff6666666666666),
        (0x4002b8ed55a15b91, 1, 0x4002666666666666),
        (0x4002b8ed55a15b91, 2, 0x4002b851eb851eb8),
        (0x4002b230d0edf6b8, 1, 0x4002666666666666),
        (0x4002b230d0edf6b8, 2, 0x4002b851eb851eb8),
        (0x400cef388d58d8ed, 1, 0x400ccccccccccccd),
        (0x400cef388d58d8ed, 2, 0x400cf5c28f5c28f6),
        (0x4005d2cc33a9b555, 1, 0x400599999999999a),
        (0x4005d2cc33a9b555, 2, 0x4005d70a3d70a3d7),
        (0x400db9ec201d5924, 1, 0x400d99999999999a),
        (0x400db9ec201d5924, 2, 0x400dc28f5c28f5c3),
        (0x400b67a2291e65ed, 1, 0x400b333333333333),
        (0x400b67a2291e65ed, 2, 0x400b70a3d70a3d71),
        (0x400fb62fea6c5be0, 1, 0x4010000000000000),
        (0x400fb62fea6c5be0, 2, 0x400fae147ae147ae),
        (0x40057b12a6c8424c, 1, 0x400599999999999a),
        (0x40057b12a6c8424c, 2, 0x4005851eb851eb85),
        (0x3fe4e072cb2d87d4, 1, 0x3fe6666666666666),
        (0x3fe4e072cb2d87d4, 2, 0x3fe4cccccccccccd),
        (0x400b8a57b94e3941, 1, 0x400b333333333333),
        (0x400b8a57b94e3941, 2, 0x400b851eb851eb85),
        (0x400ede45ea2ac4b0, 1, 0x400f333333333333),
        (0x400ede45ea2ac4b0, 2, 0x400ee147ae147ae1),
        (0x400cf344fe49aeba, 1, 0x400ccccccccccccd),
        (0x400cf344fe49aeba, 2, 0x400cf5c28f5c28f6),
        (0x40023620f06a92d9, 1, 0x4002666666666666),
        (0x40023620f06a92d9, 2, 0x40023d70a3d70a3d),
        (0x400d3d70a3d70a3d, 1, 0x400d99999999999a),
        (0x400d3d70a3d70a3d, 2, 0x400d333333333333),
        (0x400ad70a3d70a3d7, 1, 0x400b333333333333),
        (0x400ad70a3d70a3d7, 2, 0x400acccccccccccd),
        (0x3ff15c28f5c28f5c, 1, 0x3ff199999999999a),
        (0x3ff15c28f5c28f5c, 2, 0x3ff147ae147ae148),
        (0x4009f5c28f5c28f6, 1, 0x400999999999999a),
        (0x4009f5c28f5c28f6, 2, 0x400a000000000000),
        (0x40077ae147ae147b, 1, 0x4007333333333333),
        (0x40077ae147ae147b, 2, 0x4007851eb851eb85),
        (0x3ff5d70a3d70a3d7, 1, 0x3ff6666666666666),
        (0x3ff5d70a3d70a3d7, 2, 0x3ff5c28f5c28f5c3),
        (0x3ff747ae147ae147, 1, 0x3ff8000000000000),
        (0x3ff747ae147ae147, 2, 0x3ff7333333333333),
        (0x3fe451eb851eb852, 1, 0x3fe3333333333333),
        (0x3fe451eb851eb852, 2, 0x3fe47ae147ae147b),
        (0x3fd4cccccccccccd, 1, 0x3fd3333333333333),
        (0x3fd4cccccccccccd, 2, 0x3fd51eb851eb851f),
        (0x4003b851eb851eb8, 1, 0x4004000000000000),
        (0x4003b851eb851eb8, 2, 0x4003ae147ae147ae),
        (0x400a333333333333, 1, 0x400a666666666666),
        (0x400a333333333333, 2, 0x400a28f5c28f5c29),
        (0x4003cccccccccccd, 1, 0x4004000000000000),
        (0x4003cccccccccccd, 2, 0x4003d70a3d70a3d7),
        (0x3fdd1eb851eb851f, 1, 0x3fe0000000000000),
        (0x3fdd1eb851eb851f, 2, 0x3fdd70a3d70a3d71),
        (0x3ffc3d70a3d70a3d, 1, 0x3ffccccccccccccd),
        (0x3ffc3d70a3d70a3d, 2, 0x3ffc28f5c28f5c29),
        (0x3fd6147ae147ae15, 1, 0x3fd3333333333333),
        (0x3fd6147ae147ae15, 2, 0x3fd6666666666666),
        (0x4000d70a3d70a3d7, 1, 0x4000cccccccccccd),
        (0x4000d70a3d70a3d7, 2, 0x4000cccccccccccd),
        (0x3fe8cccccccccccd, 1, 0x3fe999999999999a),
        (0x3fe8cccccccccccd, 2, 0x3fe8f5c28f5c28f6),
        (0x3fbae147ae147ae2, 1, 0x3fb999999999999a),
        (0x3fbae147ae147ae2, 2, 0x3fbc28f5c28f5c29),
        (0x3ff8147ae147ae14, 1, 0x3ff8000000000000),
        (0x3ff8147ae147ae14, 2, 0x3ff8000000000000),
        (0x40017ae147ae147b, 1, 0x400199999999999a),
        (0x40017ae147ae147b, 2, 0x4001851eb851eb85),
        (0x400f7ae147ae147b, 1, 0x400f333333333333),
        (0x400f7ae147ae147b, 2, 0x400f851eb851eb85),
        (0x4001000000000000, 1, 0x4000cccccccccccd),
        (0x4001000000000000, 2, 0x4000f5c28f5c28f6),
        (0x3fe35c28f5c28f5c, 1, 0x3fe3333333333333),
        (0x3fe35c28f5c28f5c, 2, 0x3fe3333333333333),
        (0x3fcccccccccccccd, 1, 0x3fc999999999999a),
        (0x3fcccccccccccccd, 2, 0x3fcd70a3d70a3d71),
        (0x4008c28f5c28f5c2, 1, 0x4008cccccccccccd),
        (0x4008c28f5c28f5c2, 2, 0x4008b851eb851eb8),
        (0x400928f5c28f5c29, 1, 0x4008cccccccccccd),
        (0x400928f5c28f5c29, 2, 0x4009333333333333),
        (0x400f28f5c28f5c29, 1, 0x400f333333333333),
        (0x400f28f5c28f5c29, 2, 0x400f333333333333),
        (0x3fce147ae147ae15, 1, 0x3fc999999999999a),
        (0x3fce147ae147ae15, 2, 0x3fceb851eb851eb8),
        (0x3ffef5c28f5c28f5, 1, 0x3ffe666666666666),
        (0x3ffef5c28f5c28f5, 2, 0x3ffee147ae147ae1),
        (0x400d666666666666, 1, 0x400d99999999999a),
        (0x400d666666666666, 2, 0x400d5c28f5c28f5c),
    ];

    #[test]
    fn rounds_like_python() {
        for &(x, digits, want) in ROUNDED {
            let got = py_round(f64::from_bits(x), digits);
            assert_eq!(got.to_bits(), want, "round({}, {digits})", f64::from_bits(x));
        }
    }

    /// (bits, repr) pairs printed by Python 3.14's `repr`.
    #[allow(clippy::unreadable_literal)]
    const PYTHON: &[(u64, &str)] = &[
        (0x3ff0000000000000, "1.0"),
        (0xbff0000000000000, "-1.0"),
        (0x3fb999999999999a, "0.1"),
        (0x3fd3333333333334, "0.30000000000000004"),
        (0x4341c37937e08000, "1e+16"),
        (0x430c6bf526340000, "1000000000000000.0"),
        (0x42dc12218377de66, "123456789012345.6"),
        (0x3f1a36e2eb1c432d, "0.0001"),
        (0x3ee4f8b588e368f1, "1e-05"),
        (0x3f202e4b6ce5dc68, "0.00012345"),
        (0x3e8421f5f40d8376, "1.5e-07"),
        (0xc004000000000000, "-2.5"),
        (0x400f99999999999a, "3.95"),
        (0x0000000000000001, "5e-324"),
        (0x7fefffffffffffff, "1.7976931348623157e+308"),
        (0x43b0000000000000, "1.152921504606847e+18"),
        (0x4059000000000000, "100.0"),
        (0x4029000000000000, "12.5"),
        (0x8000000000000000, "-0.0"),
        (0x0000000000000000, "0.0"),
        (0x4341c37937e08000, "1e+16"),
        (0x4480f0cf064dd592, "1e+22"),
        (0x3fd5555555555555, "0.3333333333333333"),
        (0x3fe5555555555555, "0.6666666666666666"),
        (0x3fd3333333333334, "0.30000000000000004"),
        (0xbee4f8b588e368f1, "-1e-05"),
        (0x405edd2f1a9fbe77, "123.456"),
        (0x401c000000000000, "7.0"),
        (0x4132d68700000000, "1234567.0"),
        (0x3f50624dd2f1a9fc, "0.001"),
        (0x3effe00000000000, "3.039836883544922e-05"),
        (0x4042800000000000, "37.0"),
        (0xf2a74de452e6b438, "-1.989032661366619e+244"),
        (0x6513270e269e0d37, "7.761117632285041e+178"),
        (0x0c5c7fd0a6a3a450, "3.980498358697587e-249"),
        (0xd23f0824128b2f33, "-1.5432835417340557e+88"),
        (0x1818e811892f902b, "1.3647584518757569e-192"),
        (0x9531985d5d9dc9f8, "-1.3701135617873088e-206"),
        (0xe8e25d940ed90475, "-1.7160537630466207e+197"),
        (0x36f675cc81e74ef5, "6.294675241195386e-44"),
        (0x1600a35a099950d8, "1.0613447212142254e-202"),
        (0x6b0d549b6f03675a, "4.708325160387546e+207"),
        (0x3d9c172411e20b8f, "6.387016158513563e-12"),
        (0x8d116ece1738f7d9, "-9.973130378568733e-246"),
        (0x0f21ddb66cad4a26, "8.779753225680271e-236"),
        (0x90c192cfd3ac94af, "-5.795503248498993e-228"),
        (0xf28c105d1fb17c23, "-5.988180159386011e+243"),
        (0xa170b33839263059, "-1.306052388527796e-147"),
        (0x953f48f1a09f76b5, "-2.436117699484841e-206"),
        (0x0fd630f1f29d0da9, "2.233386999150174e-232"),
        (0x95e60af593bd04cf, "-3.51527970626667e-203"),
        (0x0cb1e29c658cda14, "1.5987381841032883e-247"),
        (0x3898d190f9ebdacc, "4.6678633181812096e-36"),
        (0x8e81973e0becd7b0, "-8.441872792105456e-239"),
        (0x2217beaddbc496cb, "1.9015657400796622e-144"),
        (0x6b4cb2424a23d596, "7.370437700706684e+208"),
        (0x8a6a63ec24ede6a4, "-1.7163996725272777e-258"),
        (0x922766581e27a1c0, "-3.2367190832119987e-221"),
        (0x8f6d05584ef8aa38, "-2.2818334634712625e-234"),
        (0xae97ba94d0eda82f, "-3.0536383926309363e-84"),
        (0x1a61dbe22e44158b, "1.3449551894627777e-181"),
        (0x923a736994e3bf91, "-7.317495976062606e-221"),
        (0x301850c5a38fd547, "5.249822308814304e-77"),
        (0x18f135d25f557203, "1.5450754142984396e-188"),
        (0xb64ce4228c38fb29, "-3.953625698224792e-47"),
        (0x907a70c31012f037, "-2.72491267476498e-229"),
        (0x9e7769b10f4205b4, "-6.505141861548772e-162"),
        (0x7f15052434b9b5df, "1.441484839555994e+304"),
        (0x881ed162ae2eb154, "-1.4583679262758548e-269"),
        (0xc6f877186d76b07e, "-7.939416668807721e+33"),
        (0x7731af10506bf2ef, "1.4255183989699612e+266"),
        (0xec66a78795e761d1, "-1.525315701232403e+214"),
        (0xc0f6dbf3f4c54698, "-93631.24725844932"),
        (0xc1187148066c556e, "-400466.0062726353"),
        (0x4121f7aded143b60, "588758.9630449824"),
        (0x41184a93784735a0, "397988.8674591426"),
        (0xc11f3cfbea0a8100, "-511806.9785556942"),
        (0x41022b7b5d383238, "148847.42051734193"),
        (0x40e89b203e7262e0, "50393.00762290298"),
        (0x4126e585fb7799d8, "750274.9911468579"),
        (0x411c022a50c58230, "458890.5788784353"),
        (0xc119e2f1e18140fe, "-424124.4702196269"),
        (0x412d4ebb63d5186e, "960349.6949851641"),
        (0xc1274fb8e3112197, "-763868.4434900758"),
        (0xc103fd52d9f7bbcc, "-163754.35642954556"),
        (0x411f63a76fbfe7cc, "514281.8591304987"),
        (0xc1253dbddc81f4e6, "-696030.9306789904"),
        (0xc0d58e73239bda80, "-22073.799048388842"),
        (0xc12c1fe2f8c88e77, "-921585.4859051247"),
        (0x411488beda2eb478, "336431.71306879027"),
        (0x412025eb77007dde, "529141.7324256261"),
        (0x4101d41f0b604c58, "146051.88055476802"),
        (0x4126ead73f5098ac, "750955.6236617765"),
        (0xc116bc63e5afe5a4, "-372504.97430380643"),
        (0x4117d6faee20e260, "390590.73254731856"),
        (0x41070a1e089f4598, "188739.75421003695"),
        (0x4103817344bdb7f0, "159790.40856498433"),
        (0xc0f5625565fa9438, "-87589.33739717386"),
        (0x4124bfff1f3eadfe, "679935.5610250828"),
        (0x412b24246163f9a4, "889362.1902158749"),
        (0xc0e94b6a67b76f80, "-51803.32516071107"),
        (0x411409c1a4cfe7f8, "328304.41094934894"),
        (0xc12ad08a4a23f456, "-878661.1448055606"),
        (0x411898a02ba1a760, "402984.04260884784"),
        (0x4111f5c6d6129a38, "294257.7090553376"),
        (0x412e189fc2038a94, "986191.8789332681"),
        (0x4123a613257d0460, "643849.5732194297"),
        (0xc11a4b63be456c36, "-430808.9358117016"),
        (0xc10be208ebbcff6c, "-228417.11510657833"),
        (0x41149665ba217d40, "337305.4317683764"),
        (0xc12d23f449abcbb9, "-954874.1438888229"),
        (0xc0f2b416d6a1df98, "-76609.42740046827"),
    ];

    #[test]
    fn matches_python_repr() {
        for &(bits, want) in PYTHON {
            assert_eq!(float_repr(f64::from_bits(bits)), want, "bits {bits:#018x}");
        }
    }

    #[test]
    fn specials() {
        assert_eq!(float_repr(f64::NAN), "nan");
        assert_eq!(float_repr(f64::INFINITY), "inf");
        assert_eq!(float_repr(f64::NEG_INFINITY), "-inf");
    }

    #[test]
    fn g_format_like_python() {
        assert_eq!(py_g(2.5), "2.5");
        assert_eq!(py_g(5.0), "5");
        assert_eq!(py_g(12.345), "12.345");
        assert_eq!(py_g(71582.788), "71582.8");
        assert_eq!(py_g(0.25), "0.25");
        assert_eq!(py_g(1e-7), "1e-07");
    }
}
