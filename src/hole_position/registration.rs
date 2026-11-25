//! Compare a registered planar center without rounding through a rotated frame.
use anyhow::{Context, Result, ensure};
use num_bigint::BigInt;
use num_rational::BigRational as Q;
use num_traits::{ToPrimitive, Zero};
use std::cmp::Ordering;

type Vector = [Q; 3];

fn dot(a: &Vector, b: &Vector) -> Q {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}
fn cross(a: &Vector, b: &Vector) -> Vector {
    std::array::from_fn(|i| {
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        &a[j] * &b[k] - &a[k] * &b[j]
    })
}

pub(super) struct Axes {
    pub origin: Vector,
    xy: [Vector; 2],
    norm_squared: [Q; 2],
}
impl Axes {
    pub fn new(origin: Vector, x: Vector, normal: Vector) -> Result<Self> {
        // y = n × x. Then (n × x) × n is positive X projected onto the plane.
        let y = cross(&normal, &x);
        let xy = [cross(&y, &normal), y];
        let norm_squared = std::array::from_fn(|i| dot(&xy[i], &xy[i]));
        ensure!(
            norm_squared.iter().all(|n| !n.is_zero()),
            "Measured datum directions cannot be parallel or zero"
        );
        Ok(Self {
            origin,
            xy,
            norm_squared,
        })
    }
    pub fn project(&self, delta: &Vector) -> [SignedRoot; 2] {
        std::array::from_fn(|i| {
            let dot = dot(delta, &self.xy[i]);
            SignedRoot {
                sign: dot.cmp(&Q::zero()),
                square: &dot * &dot / &self.norm_squared[i],
            }
        })
    }
}

// A signed square root represents an exact normalized dot product even when
// the length of an instrument direction contains an irrational square root.
pub(super) struct SignedRoot {
    sign: Ordering,
    square: Q,
}
impl SignedRoot {
    pub fn rational(value: &Q) -> Self {
        Self {
            sign: value.cmp(&Q::zero()),
            square: value * value,
        }
    }
    fn times(&self, k: &Q) -> Self {
        Self {
            sign: multiply(self.sign, k.cmp(&Q::zero())),
            square: &self.square * k * k,
        }
    }
    pub fn value(&self) -> Result<f64> {
        if self.square.is_zero() {
            return Ok(0.);
        }
        let exponent = self
            .square
            .denom()
            .bits()
            .saturating_sub(self.square.numer().bits())
            / 2;
        let scaled = &self.square * (BigInt::from(1) << (2 * exponent as usize));
        let value = scaled
            .to_f64()
            .context("Registered coordinate exceeds reporting range")?
            .sqrt()
            * 2_f64.powi(-(exponent as i32));
        Ok(if self.sign == Ordering::Less {
            -value
        } else {
            value
        })
    }
    pub fn offset(&self, nominal: &Q) -> Result<f64> {
        let x = self.value()?;
        let n = nominal
            .to_f64()
            .context("Nominal coordinate exceeds reporting range")?;
        // Rationalize the subtraction when x and n nearly cancel.
        if n != 0. && (0.5..=2.).contains(&(x / n)) {
            return Ok(((&self.square - nominal * nominal) / nominal)
                .to_f64()
                .context("Offset exceeds reporting range")?
                / (x / n + 1.));
        }
        Ok(x - n)
    }
}

fn multiply(a: Ordering, b: Ordering) -> Ordering {
    match b {
        Ordering::Less => a.reverse(),
        Ordering::Equal => Ordering::Equal,
        Ordering::Greater => a,
    }
}
fn add_signs(first: Ordering, second: Ordering, magnitude_comparison: Ordering) -> Ordering {
    if second == Ordering::Equal || first == second {
        return first;
    }
    if first == Ordering::Equal {
        return second;
    }
    // Opposite signs: the term with greater absolute magnitude sets the sign.
    multiply(first, magnitude_comparison)
}
fn sign_of_sum(c: &Q, root: &SignedRoot) -> Ordering {
    add_signs(c.cmp(&Q::zero()), root.sign, (c * c).cmp(&root.square))
}
pub(super) fn compare(xy: &[SignedRoot; 2], nominal: &[Q; 2], diameter: &Q) -> Ordering {
    // D²/4 - L²/4 = c + a + b, with a = -2 nx x, b = -2 ny y.
    let four = BigInt::from(4);
    let minus_two = BigInt::from(-2);
    let [a, b] = std::array::from_fn(|i| xy[i].times(&(&nominal[i] * &minus_two)));
    let c = &xy[0].square + &xy[1].square + &nominal[0] * &nominal[0] + &nominal[1] * &nominal[1]
        - diameter * diameter / &four;
    let first = sign_of_sum(&c, &a);
    if first == b.sign || first == Ordering::Equal || b.sign == Ordering::Equal {
        return add_signs(first, b.sign, Ordering::Equal);
    }
    // If c+a and b oppose one another, compare (c+a)² with b².
    let squared_constant = &c * &c + &a.square - &b.square;
    let cross = a.times(&(&c * BigInt::from(2)));
    add_signs(first, b.sign, sign_of_sum(&squared_constant, &cross))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exact_decimal::parse_decimal;
    fn q(n: i32) -> Q {
        Q::from_integer(n.into())
    }
    #[test]
    fn exact_irrational_offsets_can_cancel_at_the_limit() {
        // (sqrt(7)-1)^2 + (-sqrt(7)-1)^2 = 16 exactly.
        let xy = [
            SignedRoot {
                sign: Ordering::Greater,
                square: q(7),
            },
            SignedRoot {
                sign: Ordering::Less,
                square: q(7),
            },
        ];
        for (limit, order) in [
            ("8", Ordering::Equal),
            ("8.000000000000000001", Ordering::Less),
            ("7.999999999999999999", Ordering::Greater),
        ] {
            assert_eq!(
                compare(&xy, &[q(1), q(1)], &parse_decimal(limit).unwrap()),
                order
            );
        }
    }
    #[test]
    fn squared_radical_comparison_matches_direct_rational_arithmetic_in_every_quadrant() {
        for x in -2..=2 {
            for y in -2..=2 {
                for nx in -2..=2 {
                    for ny in -2..=2 {
                        let xy = [SignedRoot::rational(&q(x)), SignedRoot::rational(&q(y))];
                        for diameter in [1, 2, 3, 4, 5] {
                            let expected = 4 * ((x - nx) * (x - nx) + (y - ny) * (y - ny));
                            assert_eq!(
                                compare(&xy, &[q(nx), q(ny)], &q(diameter)),
                                expected.cmp(&(diameter * diameter))
                            );
                        }
                    }
                }
            }
        }
    }
}
