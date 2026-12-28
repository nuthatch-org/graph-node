use alloy::primitives::Address;
use diesel::deserialize::FromSql;
use diesel::pg::PgValue;
use diesel::serialize::ToSql;
use hex;
use serde::{self, Deserialize, Serialize};

use std::fmt::{self, Display, Formatter};
use std::ops::Deref;
use std::str::FromStr;

use crate::blockchain::BlockHash;
use crate::derive::CacheWeight;
use crate::util::stable_hash_glue::{AsBytes, impl_stable_hash};

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
const INVALID_NIBBLE: u8 = 0xff;

const HEX_NIBBLES: [u8; 256] = {
    let mut table = [INVALID_NIBBLE; 256];
    let mut i = 0u8;
    while i < 10 {
        table[b'0' as usize + i as usize] = i;
        i += 1;
    }
    let mut i = 0u8;
    while i < 6 {
        table[b'a' as usize + i as usize] = 10 + i;
        table[b'A' as usize + i as usize] = 10 + i;
        i += 1;
    }
    table
};

/// Writes the two lowercase hex characters for each byte into `out`. `out`
/// must be at least `bytes.len() * 2` bytes long.
#[inline]
fn encode_hex_into(bytes: &[u8], out: &mut [u8]) {
    debug_assert!(out.len() >= bytes.len() * 2);
    for (i, &b) in bytes.iter().enumerate() {
        out[2 * i] = HEX_DIGITS[(b >> 4) as usize];
        out[2 * i + 1] = HEX_DIGITS[(b & 0x0f) as usize];
    }
}

/// A byte array that's serialized as a hex string prefixed by `0x`.
#[derive(Clone, CacheWeight, PartialEq, Eq, PartialOrd, Ord)]
pub struct Bytes(Box<[u8]>);

impl Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl fmt::Debug for Bytes {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("Bytes(")?;
        Display::fmt(self, f)?;
        f.write_str(")")
    }
}

impl_stable_hash!(Bytes(transparent: AsBytes));

impl Bytes {
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }
}

impl Display for Bytes {
    fn fmt(&self, f: &mut Formatter) -> Result<(), fmt::Error> {
        // Encode into a stack buffer in chunks so formatting does not allocate
        // an intermediate hex string.
        const CHUNK: usize = 64;
        let mut buf = [0u8; 2 + 2 * CHUNK];
        let mut chunks = self.0.chunks(CHUNK);
        match chunks.next() {
            None => f.write_str("0x"),
            Some(first) => {
                buf[0] = b'0';
                buf[1] = b'x';
                encode_hex_into(first, &mut buf[2..]);
                let len = 2 + 2 * first.len();
                let s = std::str::from_utf8(&buf[..len]).map_err(|_| fmt::Error)?;
                f.write_str(s)?;
                for chunk in chunks {
                    let len = 2 * chunk.len();
                    encode_hex_into(chunk, &mut buf[..len]);
                    let s = std::str::from_utf8(&buf[..len]).map_err(|_| fmt::Error)?;
                    f.write_str(s)?;
                }
                Ok(())
            }
        }
    }
}

impl FromStr for Bytes {
    type Err = hex::FromHexError;

    fn from_str(s: &str) -> Result<Bytes, Self::Err> {
        let s = s.trim_start_matches("0x");
        let bytes = s.as_bytes();
        if bytes.len() % 2 != 0 {
            return Err(hex::FromHexError::OddLength);
        }
        let mut out = Vec::with_capacity(bytes.len() / 2);
        for (i, pair) in bytes.chunks_exact(2).enumerate() {
            let hi = HEX_NIBBLES[pair[0] as usize];
            if hi == INVALID_NIBBLE {
                return Err(hex::FromHexError::InvalidHexCharacter {
                    c: pair[0] as char,
                    index: 2 * i,
                });
            }
            let lo = HEX_NIBBLES[pair[1] as usize];
            if lo == INVALID_NIBBLE {
                return Err(hex::FromHexError::InvalidHexCharacter {
                    c: pair[1] as char,
                    index: 2 * i + 1,
                });
            }
            out.push((hi << 4) | lo);
        }
        Ok(Bytes(out.into()))
    }
}

impl From<&[u8]> for Bytes {
    fn from(array: &[u8]) -> Self {
        Bytes(array.into())
    }
}

impl From<Address> for Bytes {
    fn from(address: Address) -> Bytes {
        Bytes::from(address.as_ref())
    }
}

impl From<BlockHash> for Bytes {
    fn from(hash: BlockHash) -> Self {
        Bytes(hash.0)
    }
}

impl Serialize for Bytes {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;

        let hex_string = <String>::deserialize(deserializer)?;
        Bytes::from_str(&hex_string).map_err(D::Error::custom)
    }
}

impl<const N: usize> From<[u8; N]> for Bytes {
    fn from(array: [u8; N]) -> Bytes {
        Bytes(array.into())
    }
}

impl From<Vec<u8>> for Bytes {
    fn from(vec: Vec<u8>) -> Self {
        Bytes(vec.into())
    }
}

impl AsRef<[u8]> for Bytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl ToSql<diesel::sql_types::Binary, diesel::pg::Pg> for Bytes {
    fn to_sql<'b>(
        &'b self,
        out: &mut diesel::serialize::Output<'b, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        <_ as ToSql<diesel::sql_types::Binary, _>>::to_sql(self.as_slice(), &mut out.reborrow())
    }
}

impl FromSql<diesel::sql_types::Binary, diesel::pg::Pg> for Bytes {
    fn from_sql(value: PgValue) -> diesel::deserialize::Result<Self> {
        <Vec<u8> as FromSql<diesel::sql_types::Binary, _>>::from_sql(value).map(Bytes::from)
    }
}

impl From<alloy::primitives::Bytes> for Bytes {
    fn from(bytes: alloy::primitives::Bytes) -> Bytes {
        Bytes::from(bytes.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_format_matches_hex_across_chunks() {
        let input: Vec<u8> = (0..=255).collect();
        for len in [0, 1, 20, 32, 36, 63, 64, 65, 256] {
            let bytes = Bytes::from(&input[..len]);
            let expected = format!("0x{}", hex::encode(&input[..len]));
            assert_eq!(bytes.to_string(), expected);
            assert_eq!(format!("{bytes:?}"), format!("Bytes({expected})"));
        }
    }

    #[test]
    fn bytes_from_str_matches_hex_decode() {
        let input: Vec<u8> = (0..=255).collect();
        for len in [0, 1, 20, 32, 36, 63, 64, 65, 256] {
            let encoded = format!("0x{}", hex::encode(&input[..len]));
            assert_eq!(Bytes::from_str(&encoded).unwrap().as_slice(), &input[..len]);
            assert_eq!(
                Bytes::from_str(&encoded[2..]).unwrap().as_slice(),
                &input[..len]
            );
            let upper = format!("0x{}", hex::encode_upper(&input[..len]));
            assert_eq!(Bytes::from_str(&upper).unwrap().as_slice(), &input[..len]);
        }

        assert_eq!(
            Bytes::from_str("0x0").unwrap_err(),
            hex::FromHexError::OddLength
        );
        assert_eq!(
            Bytes::from_str("0x0g").unwrap_err(),
            hex::FromHexError::InvalidHexCharacter { c: 'g', index: 1 }
        );
        assert_eq!(
            Bytes::from_str("zz").unwrap_err(),
            hex::FromHexError::InvalidHexCharacter { c: 'z', index: 0 }
        );
    }

    #[test]
    fn bytes_serde_matches_display() {
        let bytes = Bytes::from(vec![0xde, 0xad, 0xbe, 0xef]);
        assert_eq!(
            serde_json::to_string(&bytes).unwrap(),
            serde_json::to_string(&"0xdeadbeef").unwrap()
        );
    }
}
