//! Exact arithmetic on finite engineering values and supplied decimal readings.
use num_bigint::BigInt;
use num_rational::BigRational;

/// Callers validate finite numeric syntax before converting. Keep the input's
/// decimal digits, including readings just outside a reported inclusive limit.
pub(crate) fn parse_decimal(s: &str) -> Option<BigRational> {
    let (mantissa, exp) = match s.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i32>().ok()?),
        None => (s, 0),
    };
    if !(-324..=308).contains(&exp) {
        return None;
    }
    let places = mantissa
        .split_once('.')
        .map_or(0, |(_, tail)| tail.len() as i32);
    let digits = mantissa.replace('.', "").parse::<BigInt>().ok()?;
    let power = exp - places;
    let scale = BigInt::from(10).pow(power.unsigned_abs());
    Some(if power >= 0 {
        BigRational::from_integer(digits * scale)
    } else {
        BigRational::new(digits, scale)
    })
}

/// Exact decimal representation of the shortest round-trip spelling of a
/// validated CAD or drawing value.
pub(crate) fn decimal(n: f64) -> BigRational {
    parse_decimal(&n.to_string()).expect("finite f64 decimal")
}
