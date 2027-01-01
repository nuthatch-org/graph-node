use alloy::primitives::I256;
use anyhow::bail;
use num_bigint;
use serde::{self, Deserialize, Serialize};
use stable_hash::StableHash;
use stable_hash::utils::AsInt;
use thiserror::Error;

use crate::prelude::alloy::primitives::{U64, U128, U256};
use std::convert::{TryFrom, TryInto};
use std::fmt;
use std::ops::{Add, BitAnd, BitOr, Div, Mul, Rem, Shl, Shr, Sub};
use std::str::FromStr;

pub use num_bigint::Sign as BigIntSign;

use crate::runtime::gas::{Gas, GasSizeOf, SaturatingInto};

// Use a private module to ensure a constructor is used.
pub use big_int::BigInt;
mod big_int {
    use std::{
        f32::consts::LOG2_10,
        fmt::{self, Display, Formatter},
    };

    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    pub struct BigInt(num_bigint::BigInt);

    impl Display for BigInt {
        fn fmt(&self, f: &mut Formatter) -> Result<(), fmt::Error> {
            use num_traits::ToPrimitive;

            // Values that fit in i128/u128 format directly with the standard
            // library, avoiding num_bigint's string conversion and allocation.
            if let Some(v) = self.0.to_i128() {
                return Display::fmt(&v, f);
            }
            if self.0.sign() != num_bigint::Sign::Minus {
                if let Some(v) = self.0.to_u128() {
                    return Display::fmt(&v, f);
                }
            }
            self.0.fmt(f)
        }
    }

    impl BigInt {
        // Postgres `numeric` has a limit documented here [https://www.postgresql.org/docs/current/datatype-numeric.htm]:
        // "Up to 131072 digits before the decimal point; up to 16383 digits after the decimal point"
        // So based on this we adopt a limit of 131072 decimal digits for big int, converted here to bits.
        pub const MAX_BITS: u32 = (131072.0 * LOG2_10) as u32 + 1; // 435_412

        pub fn new(inner: num_bigint::BigInt) -> Result<Self, anyhow::Error> {
            // `inner.bits()` won't include the sign bit, so we add 1 to account for it.
            let bits = inner.bits() + 1;
            if bits > Self::MAX_BITS as usize {
                anyhow::bail!(
                    "BigInt is too big, total bits {} (max {})",
                    bits,
                    Self::MAX_BITS
                );
            }
            Ok(Self(inner))
        }

        /// Creates a BigInt without checking the digit limit.
        pub(in super::super) fn unchecked_new(inner: num_bigint::BigInt) -> Self {
            Self(inner)
        }

        pub fn sign(&self) -> num_bigint::Sign {
            self.0.sign()
        }

        pub fn to_bytes_le(&self) -> (super::BigIntSign, Vec<u8>) {
            self.0.to_bytes_le()
        }

        pub fn to_bytes_be(&self) -> (super::BigIntSign, Vec<u8>) {
            self.0.to_bytes_be()
        }

        pub fn to_signed_bytes_le(&self) -> Vec<u8> {
            self.signed_bytes_le(&mut [0; 17]).into_owned()
        }

        /// Borrow caller storage for the minimal signed encoding of i128/u128
        /// values. Positive u128 values may need a seventeenth sign byte.
        pub fn signed_bytes_le<'a>(&self, bytes: &'a mut [u8; 17]) -> std::borrow::Cow<'a, [u8]> {
            use num_traits::ToPrimitive;
            use std::borrow::Cow;

            if let Some(v) = self.0.to_i128() {
                bytes[..16].copy_from_slice(&v.to_le_bytes());
                let mut len = 16;
                if v < 0 {
                    while len > 1 && bytes[len - 1] == 0xff && (bytes[len - 2] & 0x80) != 0 {
                        len -= 1;
                    }
                } else {
                    while len > 1 && bytes[len - 1] == 0x00 && (bytes[len - 2] & 0x80) == 0 {
                        len -= 1;
                    }
                }
                return Cow::Borrowed(&bytes[..len]);
            }
            if self.0.sign() != num_bigint::Sign::Minus {
                if let Some(v) = self.0.to_u128() {
                    bytes[..16].copy_from_slice(&v.to_le_bytes());
                    let mut len = 16;
                    while len > 1 && bytes[len - 1] == 0 {
                        len -= 1;
                    }
                    let extra = usize::from(bytes[len - 1] & 0x80 != 0);
                    bytes[len] = 0;
                    return Cow::Borrowed(&bytes[..len + extra]);
                }
            }
            Cow::Owned(self.0.to_signed_bytes_le())
        }

        pub fn bits(&self) -> usize {
            self.0.bits()
        }

        pub(in super::super) fn inner(self) -> num_bigint::BigInt {
            self.0
        }

        /// Calls `f` with whether the value is negative and its canonical
        /// little-endian magnitude bytes (with trailing zero bytes trimmed).
        /// This matches `to_bytes_le()` as used by `AsInt`, but values whose
        /// magnitude fits in 128 bits are encoded on the stack so hashing does
        /// not allocate on the heap.
        pub(super) fn with_stable_hash_parts<R>(&self, f: impl FnOnce(bool, &[u8]) -> R) -> R {
            use num_traits::ToPrimitive;

            let is_negative = self.0.sign() == num_bigint::Sign::Minus;
            let magnitude = if is_negative {
                self.0.to_i128().map(|v| v.unsigned_abs())
            } else {
                self.0.to_u128()
            };
            match magnitude {
                Some(magnitude) => {
                    let le = magnitude.to_le_bytes();
                    let len = if magnitude == 0 {
                        0
                    } else {
                        ((128 - magnitude.leading_zeros()) as usize + 7) / 8
                    };
                    f(is_negative, &le[..len])
                }
                None => {
                    let (_, bytes) = self.0.to_bytes_le();
                    f(is_negative, &bytes)
                }
            }
        }
    }
}

impl stable_hash_legacy::StableHash for BigInt {
    #[inline]
    fn stable_hash<H: stable_hash_legacy::StableHasher>(
        &self,
        sequence_number: H::Seq,
        state: &mut H,
    ) {
        self.with_stable_hash_parts(|is_negative, little_endian| {
            stable_hash_legacy::utils::AsInt {
                is_negative,
                little_endian,
            }
            .stable_hash(sequence_number, state)
        })
    }
}

impl StableHash for BigInt {
    #[inline]
    fn stable_hash<H: stable_hash::StableHasher>(&self, field_address: H::Addr, state: &mut H) {
        self.with_stable_hash_parts(|is_negative, little_endian| {
            AsInt {
                is_negative,
                little_endian,
            }
            .stable_hash(field_address, state)
        })
    }
}

#[derive(Error, Debug)]
pub enum BigIntOutOfRangeError {
    #[error("Cannot convert negative BigInt into type")]
    Negative,
    #[error("BigInt value is too large for type")]
    Overflow,
}

impl<'a> TryFrom<&'a BigInt> for u64 {
    type Error = BigIntOutOfRangeError;
    fn try_from(value: &'a BigInt) -> Result<u64, BigIntOutOfRangeError> {
        let (sign, bytes) = value.to_bytes_le();

        if sign == num_bigint::Sign::Minus {
            return Err(BigIntOutOfRangeError::Negative);
        }

        if bytes.len() > 8 {
            return Err(BigIntOutOfRangeError::Overflow);
        }

        // Replace this with u64::from_le_bytes when stabilized
        let mut n = 0u64;
        let mut shift_dist = 0;
        for b in bytes {
            n |= (b as u64) << shift_dist;
            shift_dist += 8;
        }
        Ok(n)
    }
}

impl TryFrom<BigInt> for u64 {
    type Error = BigIntOutOfRangeError;
    fn try_from(value: BigInt) -> Result<u64, BigIntOutOfRangeError> {
        (&value).try_into()
    }
}

impl fmt::Debug for BigInt {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "BigInt({})", self)
    }
}

impl BigInt {
    pub fn from_unsigned_bytes_le(bytes: &[u8]) -> Result<Self, anyhow::Error> {
        BigInt::new(num_bigint::BigInt::from_bytes_le(
            num_bigint::Sign::Plus,
            bytes,
        ))
    }

    pub fn from_signed_bytes_le(bytes: &[u8]) -> Result<Self, anyhow::Error> {
        BigInt::new(num_bigint::BigInt::from_signed_bytes_le(bytes))
    }

    pub fn from_signed_bytes_be(bytes: &[u8]) -> Result<Self, anyhow::Error> {
        BigInt::new(num_bigint::BigInt::from_signed_bytes_be(bytes))
    }

    /// Deprecated. Use try_into instead
    pub fn to_u64(&self) -> u64 {
        self.try_into().unwrap()
    }

    pub fn from_unsigned_u128(n: U128) -> Self {
        let bytes: [u8; U128::BYTES] = n.to_le_bytes();
        // Unwrap: 128 bits is much less than BigInt::MAX_BITS
        BigInt::from_unsigned_bytes_le(&bytes).unwrap()
    }

    pub fn from_unsigned_u256(n: &U256) -> Self {
        if *n <= U256::from(u64::MAX) {
            return BigInt::from(n.to::<u64>());
        }
        if n.bit_len() <= 128 {
            return BigInt::from(n.to::<u128>());
        }
        let bytes: [u8; U256::BYTES] = n.to_le_bytes();
        let len = bytes
            .iter()
            .rposition(|&b| b != 0)
            .map_or(0, |last| last + 1);
        // Unwrap: 256 bits is much less than BigInt::MAX_BITS
        BigInt::from_unsigned_bytes_le(&bytes[..len]).unwrap()
    }

    pub fn from_i256(n: &I256) -> Self {
        let bytes: [u8; I256::BYTES] = n.to_le_bytes();
        // Unwrap: 256 bits is much less than BigInt::MAX_BITS
        BigInt::from_signed_bytes_le(&bytes).unwrap()
    }

    pub fn to_i256(&self) -> Result<I256, anyhow::Error> {
        let bytes = self.to_signed_bytes_le();
        anyhow::ensure!(
            bytes.len() <= I256::BYTES,
            "BigInt value `{}` does not fit into int256",
            self
        );
        let fill: u8 = if self.sign() == BigIntSign::Minus {
            0xFF
        } else {
            0x00
        };
        let mut buf = [fill; I256::BYTES];
        buf[..bytes.len()].copy_from_slice(&bytes);
        Ok(I256::from_le_bytes(buf))
    }

    pub fn to_unsigned_u256(&self) -> Result<U256, anyhow::Error> {
        let (sign, bytes) = self.to_bytes_le();
        if sign != BigIntSign::Plus && sign != BigIntSign::NoSign {
            bail!(
                "BigInt value is negative, cannot convert to unsigned U256: {}",
                self
            );
        }
        anyhow::ensure!(
            bytes.len() <= U256::BYTES,
            "BigInt value `{}` does not fit into uint256",
            self
        );
        Ok(U256::from_le_slice(&bytes))
    }

    pub fn pow(self, exponent: u8) -> Result<BigInt, anyhow::Error> {
        use num_traits::pow::Pow;

        BigInt::new(self.inner().pow(&exponent))
    }
}

impl From<i8> for BigInt {
    fn from(i: i8) -> BigInt {
        BigInt::unchecked_new(i.into())
    }
}

impl From<i16> for BigInt {
    fn from(i: i16) -> BigInt {
        BigInt::unchecked_new(i.into())
    }
}

impl From<i32> for BigInt {
    fn from(i: i32) -> BigInt {
        BigInt::unchecked_new(i.into())
    }
}

impl From<i64> for BigInt {
    fn from(i: i64) -> BigInt {
        BigInt::unchecked_new(i.into())
    }
}

impl From<i128> for BigInt {
    fn from(i: i128) -> BigInt {
        BigInt::unchecked_new(i.into())
    }
}

impl From<u128> for BigInt {
    fn from(i: u128) -> BigInt {
        BigInt::unchecked_new(i.into())
    }
}

impl From<u8> for BigInt {
    fn from(i: u8) -> BigInt {
        BigInt::unchecked_new(i.into())
    }
}

impl From<u16> for BigInt {
    fn from(i: u16) -> BigInt {
        BigInt::unchecked_new(i.into())
    }
}

impl From<u32> for BigInt {
    fn from(i: u32) -> BigInt {
        BigInt::unchecked_new(i.into())
    }
}

impl From<u64> for BigInt {
    fn from(i: u64) -> BigInt {
        BigInt::unchecked_new(i.into())
    }
}

impl From<U64> for BigInt {
    /// This implementation assumes that U64 represents an unsigned U64,
    /// and not a signed U64 (aka int64 in Solidity). Right now, this is
    /// all we need (for block numbers). If it ever becomes necessary to
    /// handle signed U64s, we should add the same
    /// `{to,from}_{signed,unsigned}_u64` methods that we have for U64.
    fn from(n: U64) -> BigInt {
        BigInt::from(n.to::<u64>())
    }
}

impl FromStr for BigInt {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<BigInt, Self::Err> {
        num_bigint::BigInt::from_str(s)
            .map_err(anyhow::Error::from)
            .and_then(BigInt::new)
    }
}

impl Serialize for BigInt {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for BigInt {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;

        let decimal_string = <String>::deserialize(deserializer)?;
        BigInt::from_str(&decimal_string).map_err(D::Error::custom)
    }
}

impl Add for BigInt {
    type Output = BigInt;

    fn add(self, other: BigInt) -> BigInt {
        BigInt::unchecked_new(self.inner().add(other.inner()))
    }
}

impl Sub for BigInt {
    type Output = BigInt;

    fn sub(self, other: BigInt) -> BigInt {
        BigInt::unchecked_new(self.inner().sub(other.inner()))
    }
}

impl Mul for BigInt {
    type Output = BigInt;

    fn mul(self, other: BigInt) -> BigInt {
        BigInt::unchecked_new(self.inner().mul(other.inner()))
    }
}

impl Div for BigInt {
    type Output = BigInt;

    fn div(self, other: BigInt) -> BigInt {
        if other == BigInt::from(0) {
            panic!("Cannot divide by zero-valued `BigInt`!")
        }

        BigInt::unchecked_new(self.inner().div(other.inner()))
    }
}

impl Rem for BigInt {
    type Output = BigInt;

    fn rem(self, other: BigInt) -> BigInt {
        BigInt::unchecked_new(self.inner().rem(other.inner()))
    }
}

impl BitOr for BigInt {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        BigInt::unchecked_new(self.inner().bitor(other.inner()))
    }
}

impl BitAnd for BigInt {
    type Output = Self;

    fn bitand(self, other: Self) -> Self {
        BigInt::unchecked_new(self.inner().bitand(other.inner()))
    }
}

impl Shl<u8> for BigInt {
    type Output = Self;

    fn shl(self, bits: u8) -> Self {
        BigInt::unchecked_new(self.inner().shl(bits.into()))
    }
}

impl Shr<u8> for BigInt {
    type Output = Self;

    fn shr(self, bits: u8) -> Self {
        BigInt::unchecked_new(self.inner().shr(bits.into()))
    }
}

impl GasSizeOf for BigInt {
    fn gas_size_of(&self) -> Gas {
        // Add one to always have an upper bound on the number of bytes required to represent the
        // number, and so that `0` has a size of 1.
        let n_bytes = self.bits() / 8 + 1;
        n_bytes.saturating_into()
    }
}

#[cfg(test)]
mod test {
    use alloy::primitives::U64;

    use super::{super::test::same_stable_hash, BigInt};

    /// Compute 2^n via repeated doubling so we can build values larger than
    /// `BigInt::pow`'s u8 exponent limit.
    fn pow2(n: u32) -> BigInt {
        let mut acc = BigInt::from(1u64);
        for _ in 0..n {
            acc = acc * BigInt::from(2u64);
        }
        acc
    }

    #[test]
    fn to_i256_succeeds_at_boundaries() {
        let one = BigInt::from(1u64);
        let i256_max = pow2(255) - one.clone();
        let i256_min = BigInt::from(0) - pow2(255);

        for v in &[
            BigInt::from(0),
            BigInt::from(1),
            BigInt::from(-1),
            i256_max.clone(),
            i256_min.clone(),
        ] {
            let i = v.to_i256().expect("in-range value should convert");
            let back = BigInt::from_i256(&i);
            assert_eq!(&back, v, "round-trip failed for {}", v);
        }
    }

    #[test]
    fn to_i256_errors_outside_range() {
        let one = BigInt::from(1u64);
        let just_above_max = pow2(255);
        let just_below_min = BigInt::from(0) - pow2(255) - one;
        let way_above = pow2(300);
        let way_below = BigInt::from(0) - pow2(300);

        for v in &[just_above_max, just_below_min, way_above, way_below] {
            assert!(
                v.to_i256().is_err(),
                "out-of-range value {} should error, not panic",
                v
            );
        }
    }

    #[test]
    fn to_unsigned_u256_errors_outside_range() {
        let just_above_max = pow2(256);
        let way_above = pow2(300);

        for v in &[just_above_max, way_above] {
            assert!(
                v.to_unsigned_u256().is_err(),
                "value {} above u256::MAX should error, not panic",
                v
            );
        }

        assert!(
            BigInt::from(-1).to_unsigned_u256().is_err(),
            "negative value should error"
        );
    }

    #[test]
    fn bigint_to_from_u64() {
        for n in 0..100 {
            let u = U64::from(n);
            let bn = BigInt::from(u);
            assert_eq!(n, bn.to_u64());
        }
    }

    #[test]
    fn big_int_stable_hash_same_as_int() {
        same_stable_hash(0, BigInt::from(0u64));
        same_stable_hash(1, BigInt::from(1u64));
        same_stable_hash(1u64 << 20, BigInt::from(1u64 << 20));

        same_stable_hash(
            -1,
            BigInt::from_signed_bytes_le(&(-1i32).to_le_bytes()).unwrap(),
        );
    }

    /// Reference implementation of the stable hash encoding: always goes
    /// through `to_bytes_le()` and allocates.
    struct RawBigInt<'a>(&'a BigInt);

    impl stable_hash::StableHash for RawBigInt<'_> {
        fn stable_hash<H: stable_hash::StableHasher>(&self, field_address: H::Addr, state: &mut H) {
            stable_hash::StableHash::stable_hash(
                &stable_hash::utils::AsInt {
                    is_negative: self.0.sign() == super::BigIntSign::Minus,
                    little_endian: &self.0.to_bytes_le().1,
                },
                field_address,
                state,
            );
        }
    }

    impl stable_hash_legacy::StableHash for RawBigInt<'_> {
        fn stable_hash<H: stable_hash_legacy::StableHasher>(
            &self,
            sequence_number: H::Seq,
            state: &mut H,
        ) {
            stable_hash_legacy::prelude::StableHash::stable_hash(
                &stable_hash_legacy::utils::AsInt {
                    is_negative: self.0.sign() == super::BigIntSign::Minus,
                    little_endian: &self.0.to_bytes_le().1,
                },
                sequence_number,
                state,
            );
        }
    }

    fn bigint_test_values() -> Vec<BigInt> {
        use std::str::FromStr;

        let mut values = vec![
            BigInt::from(0),
            BigInt::from(1),
            BigInt::from(-1),
            BigInt::from(i64::MIN),
            BigInt::from(i64::MAX),
            BigInt::from(u64::MAX),
            BigInt::from(i128::MIN),
            BigInt::from(i128::MAX),
            BigInt::from(u128::MAX),
            BigInt::from_str("170141183460469231731687303715884105728").unwrap(), // 2^127
            BigInt::from_str("-170141183460469231731687303715884105728").unwrap(),
            BigInt::from_str("340282366920938463463374607431768211456").unwrap(), // 2^128
            BigInt::from_str("-340282366920938463463374607431768211456").unwrap(),
            BigInt::from_str("1606938044258990275541962092341162602522202993782792835301376")
                .unwrap(), // 2^200
            BigInt::from_str("-1606938044258990275541962092341162602522202993782792835301376")
                .unwrap(),
        ];
        // Values whose magnitude has trailing zero bytes.
        values.push(BigInt::from_unsigned_bytes_le(&[0, 0, 1]).unwrap());
        values.push(BigInt::from_unsigned_bytes_le(&[0, 0, 0]).unwrap());
        values.push(BigInt::from_unsigned_bytes_le(&[1, 0, 0, 0]).unwrap());
        values
    }

    #[test]
    fn big_int_stable_hash_fast_path_matches_reference() {
        for value in bigint_test_values() {
            let actual_fast = stable_hash::crypto_stable_hash(&value);
            let expected_fast = stable_hash::crypto_stable_hash(&RawBigInt(&value));
            assert_eq!(actual_fast, expected_fast, "fast hash mismatch for {value}");

            let actual_legacy = super::super::test::crypto_stable_hash(&value);
            let expected_legacy = super::super::test::crypto_stable_hash(&RawBigInt(&value));
            assert_eq!(
                actual_legacy, expected_legacy,
                "legacy hash mismatch for {value}"
            );
        }
    }

    #[test]
    fn big_int_display_matches_num_bigint() {
        for value in bigint_test_values() {
            let expected = value.to_bytes_le();
            assert_eq!(value.sign(), expected.0);
            let n = num_bigint::BigInt::from_bytes_le(expected.0, &expected.1);
            assert_eq!(value.to_string(), n.to_string());
            let serialized = serde_json::to_string(&value).unwrap();
            assert_eq!(serialized, format!("\"{n}\""));
        }
    }

    #[test]
    fn big_int_to_signed_bytes_le_matches_num_bigint() {
        for value in bigint_test_values() {
            let (sign, magnitude) = value.to_bytes_le();
            let n = num_bigint::BigInt::from_bytes_le(sign, &magnitude);
            let mut scratch = [0xff; 17];
            assert_eq!(
                value.signed_bytes_le(&mut scratch).as_ref(),
                n.to_signed_bytes_le()
            );
            assert_eq!(
                value.to_signed_bytes_le(),
                n.to_signed_bytes_le(),
                "signed bytes mismatch for {value}"
            );
        }
    }

    #[test]
    fn big_int_from_unsigned_u256_matches_bytes_path() {
        use crate::prelude::alloy::primitives::U256;

        let cases = [
            U256::ZERO,
            U256::from(1u64),
            U256::from(u64::MAX),
            U256::from(u64::MAX) + U256::from(1u64),
            U256::from(u128::MAX),
            U256::from(u128::MAX) + U256::from(1u64),
            U256::MAX,
            U256::MAX - U256::from(1u64),
            U256::from(1u64) << 200,
        ];
        for n in cases {
            let expected = BigInt::from_unsigned_bytes_le(&n.to_le_bytes::<32>()).unwrap();
            assert_eq!(BigInt::from_unsigned_u256(&n), expected);
        }
    }
}
