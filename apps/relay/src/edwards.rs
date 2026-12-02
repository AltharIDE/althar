//! Just enough of edwards25519 to refuse keys and signature points of small order, which `ring`'s verification
//! doesn't: under the identity key, `R` = identity and `S` = 0 verifies for any message. A point is decoded as
//! RFC 8032 §5.1.3 says, and is of small order when eight times it is the identity.
//!
//! Field elements are four 64-bit limbs, kept below 2^256 and reduced fully only to compare. This runs once per key
//! read and twice per signature checked, so it is written to be plain rather than fast or constant-time: every
//! input is public.

use std::sync::OnceLock;

type Fe = [u64; 4];

const ZERO: Fe = [0; 4];
const ONE: Fe = [1, 0, 0, 0];
/// 2^255 - 19.
const P: Fe = [
    0xffff_ffff_ffff_ffed,
    u64::MAX,
    u64::MAX,
    0x7fff_ffff_ffff_ffff,
];
/// p - 2, the exponent that inverts.
const P_MINUS_2: Fe = [
    0xffff_ffff_ffff_ffeb,
    u64::MAX,
    u64::MAX,
    0x7fff_ffff_ffff_ffff,
];
/// (p - 5) / 8 = 2^252 - 3, the exponent of RFC 8032's square root.
const P_MINUS_5_OVER_8: Fe = [
    0xffff_ffff_ffff_fffd,
    u64::MAX,
    u64::MAX,
    0x0fff_ffff_ffff_ffff,
];
/// (p - 1) / 4 = 2^253 - 5: 2 to this power is a square root of -1.
const P_MINUS_1_OVER_4: Fe = [
    0xffff_ffff_ffff_fffb,
    u64::MAX,
    u64::MAX,
    0x1fff_ffff_ffff_ffff,
];

/// `r + carry * 2^256`, folded back below 2^256 with 2^256 ≡ 38.
fn fold(mut r: Fe, mut carry: u128) -> Fe {
    while carry != 0 {
        let mut add = carry * 38;
        for limb in &mut r {
            let sum = u128::from(*limb) + add;
            *limb = sum as u64;
            add = sum >> 64;
        }
        carry = add;
    }
    r
}

fn add(a: Fe, b: Fe) -> Fe {
    let mut r = ZERO;
    let mut carry = 0u128;
    for index in 0..4 {
        let sum = u128::from(a[index]) + u128::from(b[index]) + carry;
        r[index] = sum as u64;
        carry = sum >> 64;
    }
    fold(r, carry)
}

/// `a - b` as integers, and whether it borrowed.
fn sub_raw(a: Fe, b: Fe) -> (Fe, bool) {
    let mut r = ZERO;
    let mut borrow = false;
    for index in 0..4 {
        let (difference, first) = a[index].overflowing_sub(b[index]);
        let (difference, second) = difference.overflowing_sub(u64::from(borrow));
        r[index] = difference;
        borrow = first || second;
    }
    (r, borrow)
}

/// The value reduced below p. Anything below 2^256 is below 3p, so p comes off at most twice.
fn canon(mut a: Fe) -> Fe {
    for _ in 0..2 {
        let (reduced, borrow) = sub_raw(a, P);
        if !borrow {
            a = reduced;
        }
    }
    a
}

fn neg(a: Fe) -> Fe {
    // p - a for a below p is in 1..=p, which reduces to a value below 2^256 with no borrow.
    sub_raw(P, canon(a)).0
}

fn sub(a: Fe, b: Fe) -> Fe {
    add(a, neg(b))
}

fn mul(a: Fe, b: Fe) -> Fe {
    let mut wide = [0u64; 8];
    for i in 0..4 {
        let mut carry = 0u128;
        for j in 0..4 {
            let product = u128::from(wide[i + j]) + u128::from(a[i]) * u128::from(b[j]) + carry;
            wide[i + j] = product as u64;
            carry = product >> 64;
        }
        wide[i + 4] = carry as u64;
    }
    let mut r = ZERO;
    let mut carry = 0u128;
    for index in 0..4 {
        let sum = u128::from(wide[index]) + 38 * u128::from(wide[index + 4]) + carry;
        r[index] = sum as u64;
        carry = sum >> 64;
    }
    fold(r, carry)
}

fn square(a: Fe) -> Fe {
    mul(a, a)
}

fn pow(base: Fe, exponent: Fe) -> Fe {
    let mut result = ONE;
    for bit in (0..256).rev() {
        result = square(result);
        if (exponent[bit / 64] >> (bit % 64)) & 1 == 1 {
            result = mul(result, base);
        }
    }
    result
}

fn equal(a: Fe, b: Fe) -> bool {
    canon(a) == canon(b)
}

fn small(value: u64) -> Fe {
    [value, 0, 0, 0]
}

struct Constants {
    /// The curve's d, -121665/121666.
    d: Fe,
    /// A square root of -1.
    sqrt_m1: Fe,
}

fn constants() -> &'static Constants {
    static CONSTANTS: OnceLock<Constants> = OnceLock::new();
    CONSTANTS.get_or_init(|| Constants {
        d: mul(neg(small(121_665)), pow(small(121_666), P_MINUS_2)),
        sqrt_m1: pow(small(2), P_MINUS_1_OVER_4),
    })
}

/// A point in extended coordinates: x = X/Z, y = Y/Z, xy = T/Z.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Point {
    x: Fe,
    y: Fe,
    z: Fe,
    // Kept up to date so the tests' addition can use it; doubling doesn't need it.
    #[cfg_attr(not(test), allow(dead_code))]
    t: Fe,
}

impl Point {
    /// Decodes 32 bytes as RFC 8032 §5.1.3 says, refusing a `y` of p or more, an `x` that doesn't exist, and the
    /// negative zero.
    pub(crate) fn decode(bytes: &[u8; 32]) -> Option<Self> {
        let sign = bytes[31] >> 7;
        let mut y = ZERO;
        for (index, limb) in y.iter_mut().enumerate() {
            let mut word = [0u8; 8];
            word.copy_from_slice(&bytes[index * 8..index * 8 + 8]);
            *limb = u64::from_le_bytes(word);
        }
        y[3] &= 0x7fff_ffff_ffff_ffff;
        if canon(y) != y {
            return None;
        }
        let constants = constants();
        let y2 = square(y);
        let u = sub(y2, ONE);
        let v = add(mul(constants.d, y2), ONE);
        let v3 = mul(square(v), v);
        let v7 = mul(square(v3), v);
        let mut x = mul(mul(u, v3), pow(mul(u, v7), P_MINUS_5_OVER_8));
        let vx2 = mul(v, square(x));
        if equal(vx2, u) {
        } else if equal(vx2, neg(u)) {
            x = mul(x, constants.sqrt_m1);
        } else {
            return None;
        }
        let mut x = canon(x);
        if x == ZERO && sign == 1 {
            return None;
        }
        if (x[0] & 1) as u8 != sign {
            x = canon(neg(x));
        }
        Some(Self {
            x,
            y,
            z: ONE,
            t: mul(x, y),
        })
    }

    fn is_identity(&self) -> bool {
        canon(self.x) == ZERO && equal(self.y, self.z)
    }

    /// Twice the point (dbl-2008-hwcd, a = -1).
    fn double(&self) -> Self {
        let a = square(self.x);
        let b = square(self.y);
        let c = add(square(self.z), square(self.z));
        let d = neg(a);
        let e = sub(sub(square(add(self.x, self.y)), a), b);
        let g = add(d, b);
        let f = sub(g, c);
        let h = sub(d, b);
        Self {
            x: mul(e, f),
            y: mul(g, h),
            t: mul(e, h),
            z: mul(f, g),
        }
    }

    /// Whether eight times the point is the identity: one of the eight points of the curve's small subgroup.
    pub(crate) fn has_small_order(&self) -> bool {
        self.double().double().double().is_identity()
    }
}

/// Addition, multiplication by a scalar and encoding: what the tests use to check the arithmetic above against the
/// curve's known points and order. The relay itself only decodes and doubles.
#[cfg(test)]
impl Point {
    fn identity() -> Self {
        Self {
            x: ZERO,
            y: ONE,
            z: ONE,
            t: ZERO,
        }
    }

    /// The sum of two points (add-2008-hwcd-3, a = -1).
    fn add(&self, other: &Self) -> Self {
        let d2 = add(constants().d, constants().d);
        let a = mul(sub(self.y, self.x), sub(other.y, other.x));
        let b = mul(add(self.y, self.x), add(other.y, other.x));
        let c = mul(mul(self.t, d2), other.t);
        let d = mul(add(self.z, self.z), other.z);
        let (e, f, g, h) = (sub(b, a), sub(d, c), add(d, c), add(b, a));
        Self {
            x: mul(e, f),
            y: mul(g, h),
            t: mul(e, h),
            z: mul(f, g),
        }
    }

    /// The point times a scalar written in 32 little-endian bytes.
    fn times(&self, scalar: &[u8; 32]) -> Self {
        let mut result = Self::identity();
        for bit in (0..256).rev() {
            result = result.double();
            if (scalar[bit / 8] >> (bit % 8)) & 1 == 1 {
                result = result.add(self);
            }
        }
        result
    }

    /// The point's 32-byte encoding.
    fn encode(&self) -> [u8; 32] {
        let inverse = pow(self.z, P_MINUS_2);
        let x = canon(mul(self.x, inverse));
        let y = canon(mul(self.y, inverse));
        let mut bytes = [0u8; 32];
        for (index, limb) in y.iter().enumerate() {
            bytes[index * 8..index * 8 + 8].copy_from_slice(&limb.to_le_bytes());
        }
        bytes[31] |= ((x[0] & 1) as u8) << 7;
        bytes
    }
}

/// The order of the prime subgroup, ℓ = 2^252 + 27742317777372353535851937790883648493, little-endian.
pub(crate) const ORDER: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
];

/// Whether a scalar written in 32 little-endian bytes is below ℓ, as a signature's `S` must be.
pub(crate) fn canonical_scalar(scalar: &[u8; 32]) -> bool {
    for index in (0..32).rev() {
        if scalar[index] != ORDER[index] {
            return scalar[index] < ORDER[index];
        }
    }
    false
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The base point: y = 4/5, x even.
    pub(crate) const BASE: [u8; 32] = [
        0x58, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
        0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
        0x66, 0x66,
    ];

    fn decode(bytes: &[u8; 32]) -> Point {
        match Point::decode(bytes) {
            Some(point) => point,
            None => panic!("{bytes:02x?} decodes"),
        }
    }

    #[test]
    fn the_base_point_has_the_prime_order() {
        let base = decode(&BASE);
        assert!(!base.has_small_order());
        assert!(base.times(&ORDER).is_identity());
        assert!(!base.times(&[2; 32]).is_identity());
        assert_eq!(base.encode(), BASE);
        assert_eq!(base.double().encode(), base.add(&base).encode());
        assert!(equal(square(constants().sqrt_m1), neg(ONE)));
    }

    /// Every point of the small subgroup, found from points off the prime subgroup: ℓ times a point is its small
    /// part, and the eight small parts are the multiples of any one of order eight.
    pub(crate) fn small_order_points() -> Vec<[u8; 32]> {
        let mut generator = None;
        for y in 2u8..=255 {
            let mut bytes = [0u8; 32];
            bytes[0] = y;
            let Some(point) = Point::decode(&bytes) else {
                continue;
            };
            let torsion = point.times(&ORDER);
            if !torsion.double().double().is_identity() {
                generator = Some(torsion);
                break;
            }
        }
        let Some(generator) = generator else {
            panic!("a point of order eight among the first y");
        };
        let mut points = Vec::new();
        let mut current = Point::identity();
        for _ in 0..8 {
            points.push(current.encode());
            current = current.add(&generator);
        }
        points
    }

    #[test]
    fn finds_all_eight_points_of_small_order_and_only_those() {
        let points = small_order_points();
        let mut distinct = points.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 8);
        for bytes in &points {
            assert!(decode(bytes).has_small_order(), "{bytes:02x?}");
        }
        // The identity, (0, -1), and the all-zero encoding, which is a point of order four.
        let mut identity = [0u8; 32];
        identity[0] = 1;
        assert!(points.contains(&identity));
        let mut minus_one = [0xffu8; 32];
        minus_one[0] = 0xec;
        minus_one[31] = 0x7f;
        assert!(points.contains(&minus_one));
        assert!(points.contains(&[0u8; 32]));
        // libsodium's list has this point of order eight.
        let order_eight = [
            0x26, 0xe8, 0x95, 0x8f, 0xc2, 0xb2, 0x27, 0xb0, 0x45, 0xc3, 0xf4, 0x89, 0xf2, 0xef,
            0x98, 0xf0, 0xd5, 0xdf, 0xac, 0x05, 0xd3, 0xc6, 0x33, 0x39, 0xb1, 0x38, 0x02, 0x88,
            0x6d, 0x53, 0xfc, 0x05,
        ];
        assert!(points.contains(&order_eight));
        // A key with a small part but a prime-order part too is not of small order.
        let mixed = decode(&BASE).add(&decode(&order_eight));
        assert!(!mixed.has_small_order());
    }

    #[test]
    fn refuses_encodings_rfc_8032_refuses() {
        // y = p, which reads as 0: not canonical.
        let mut p = [0xffu8; 32];
        p[0] = 0xed;
        p[31] = 0x7f;
        assert!(Point::decode(&p).is_none());
        // y = p + 1, which reads as 1.
        p[0] = 0xee;
        assert!(Point::decode(&p).is_none());
        // x = 0 with the sign bit set.
        let mut negative_zero = [0u8; 32];
        negative_zero[0] = 1;
        negative_zero[31] = 0x80;
        assert!(Point::decode(&negative_zero).is_none());
        // About half of all y have no x on the curve; those don't decode, and those that do encode back the same.
        let mut decoded = 0;
        for y in 2u8..=41 {
            let mut bytes = [0u8; 32];
            bytes[0] = y;
            if let Some(point) = Point::decode(&bytes) {
                decoded += 1;
                assert_eq!(point.encode(), bytes);
            }
        }
        assert!((5..=35).contains(&decoded), "{decoded}");
    }

    #[test]
    fn reads_scalars_below_the_order_as_canonical() {
        assert!(canonical_scalar(&[0; 32]));
        assert!(!canonical_scalar(&ORDER));
        let mut below = ORDER;
        below[0] -= 1;
        assert!(canonical_scalar(&below));
        let mut above = ORDER;
        above[1] += 1;
        assert!(!canonical_scalar(&above));
        assert!(!canonical_scalar(&[0xff; 32]));
    }
}
