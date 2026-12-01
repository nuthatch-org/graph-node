use diesel::sql_types::{Binary, Nullable};
use diesel_derives::QueryableByName;
use graph::prelude::transaction_receipt::LightTransactionReceipt;
use graph::prelude::{hex, serde_json as json};
use itertools::Itertools;
use std::convert::TryFrom;

/// Type that comes straight out of a SQL query
#[derive(QueryableByName)]
pub(crate) struct RawTransactionReceipt {
    #[diesel(sql_type = Binary)]
    transaction_hash: Vec<u8>,
    #[diesel(sql_type = Binary)]
    transaction_index: Vec<u8>,
    #[diesel(sql_type = Nullable<Binary>)]
    block_hash: Option<Vec<u8>>,
    #[diesel(sql_type = Nullable<Binary>)]
    block_number: Option<Vec<u8>>,
    #[diesel(sql_type = Nullable<Binary>)]
    gas_used: Option<Vec<u8>>,
    #[diesel(sql_type = Nullable<Binary>)]
    status: Option<Vec<u8>>,
}

impl RawTransactionReceipt {
    /// Get the receipts from the JSON for a block. This must produce the same
    /// receipts as the query that gets them from uncompressed blocks
    pub(crate) fn from_block(block: &json::Value) -> Result<Vec<Self>, anyhow::Error> {
        match block.get("transaction_receipts") {
            None => Ok(Vec::new()),
            Some(json::Value::Array(receipts)) => receipts.iter().map(Self::from_json).collect(),
            Some(_) => anyhow::bail!("transaction receipts are not an array"),
        }
    }

    fn from_json(receipt: &json::Value) -> Result<Self, anyhow::Error> {
        let optional = |key: &str| match receipt.get(key) {
            None | Some(json::Value::Null) => Ok(None),
            Some(json::Value::String(text)) => hex_to_bytes(text).map(Some),
            Some(value) => Err(anyhow::anyhow!("`{key}` is not a string: {value}")),
        };
        let required = |key: &str| {
            optional(key)?
                .ok_or_else(|| anyhow::anyhow!("transaction receipt does not have `{key}`"))
        };
        Ok(RawTransactionReceipt {
            transaction_hash: required("transactionHash")?,
            transaction_index: required("transactionIndex")?,
            block_hash: optional("blockHash")?,
            block_number: optional("blockNumber")?,
            gas_used: optional("gasUsed")?,
            status: optional("status")?,
        })
    }
}

/// Do the same as the SQL function `ethereum_hex_to_bytea`
fn hex_to_bytes(text: &str) -> Result<Vec<u8>, anyhow::Error> {
    let digits = text
        .strip_prefix("0x")
        .filter(|digits| !digits.is_empty())
        .ok_or_else(|| anyhow::anyhow!("invalid hexadecimal string `{text}`"))?;
    let bytes = if digits.len() % 2 == 0 {
        hex::decode(digits)
    } else {
        hex::decode(format!("0{digits}"))
    };
    bytes.map_err(|e| anyhow::anyhow!("invalid hexadecimal string `{text}`: {e}"))
}

impl TryFrom<RawTransactionReceipt> for LightTransactionReceipt {
    type Error = anyhow::Error;

    fn try_from(value: RawTransactionReceipt) -> Result<Self, Self::Error> {
        let RawTransactionReceipt {
            transaction_hash,
            transaction_index,
            block_hash,
            block_number,
            gas_used,
            status,
        } = value;

        let transaction_hash = drain_vector(transaction_hash)?;
        let transaction_index = drain_vector(transaction_index)?;
        let block_hash = block_hash.map(drain_vector).transpose()?;
        let block_number = block_number.map(drain_vector).transpose()?;
        let gas_used = gas_used.map(drain_vector).transpose()?;

        // Convert big-endian bytes to numbers
        let transaction_index = u64::from_be_bytes(transaction_index);
        let block_number = block_number.map(u64::from_be_bytes);
        let gas_used = gas_used.map(u64::from_be_bytes).unwrap_or(0);

        // Status is non-zero for success, zero for failure. Works for any byte length.
        // Defaults to true for pre-Byzantium receipts (no status field), consistent with alloy.
        let status = status
            .map(|bytes| bytes.iter().any(|&b| b != 0))
            .unwrap_or(true);

        Ok(LightTransactionReceipt {
            transaction_hash: transaction_hash.into(),
            transaction_index,
            block_hash: block_hash.map(Into::into),
            block_number,
            gas_used,
            status,
        })
    }
}

/// Converts Vec<u8> to [u8; N], where N is the vector's expected length.
/// Fails if input size is larger than output size.
pub(crate) fn drain_vector<const N: usize>(input: Vec<u8>) -> Result<[u8; N], anyhow::Error> {
    anyhow::ensure!(input.len() <= N, "source is larger than output");
    let mut output = [0u8; N];
    let start = output.len() - input.len();
    output[start..].iter_mut().set_from(input);
    Ok(output)
}

#[test]
fn test_hex_to_bytes() {
    assert_eq!(vec![1], hex_to_bytes("0x1").unwrap());
    assert_eq!(vec![0], hex_to_bytes("0x0").unwrap());
    assert_eq!(
        vec![0xde, 0xad, 0xbe, 0xef],
        hex_to_bytes("0xdeadbeef").unwrap()
    );
    for text in ["", "0x", "1", "0xzz"] {
        hex_to_bytes(text).unwrap_err();
    }
}

#[test]
fn test_receipts_from_block() {
    use json::json;

    let receipts = |value: json::Value| {
        RawTransactionReceipt::from_block(&json!({ "transaction_receipts": value })).and_then(
            |receipts| {
                receipts
                    .into_iter()
                    .map(LightTransactionReceipt::try_from)
                    .collect::<Result<Vec<_>, _>>()
            },
        )
    };
    let hash = format!("0x{}", "ab".repeat(32));

    // Receipts from before the Byzantium fork do not have a status
    let act = receipts(json!([
        { "transactionHash": hash, "transactionIndex": "0x1", "status": "0x0" },
        { "transactionHash": hash, "transactionIndex": "0x2", "status": null },
        { "transactionHash": hash, "transactionIndex": "0x3", "status": "0x1", "gasUsed": "0x5208" },
    ]))
    .unwrap();
    let act: Vec<_> = act
        .iter()
        .map(|r| (r.transaction_index, r.status, r.gas_used))
        .collect();
    assert_eq!(vec![(1, false, 0), (2, true, 0), (3, true, 21000)], act);

    assert!(receipts(json!([])).unwrap().is_empty());
    assert!(
        RawTransactionReceipt::from_block(&json!({}))
            .unwrap()
            .is_empty()
    );
    receipts(json!(null)).unwrap_err();
    receipts(json!([{ "transactionIndex": "0x1" }])).unwrap_err();
    receipts(json!([{ "transactionHash": hash, "transactionIndex": 1 }])).unwrap_err();
}

#[test]
fn test_drain_vector() {
    let input = vec![191, 153, 17];
    let expected_output = [0, 0, 0, 0, 0, 191, 153, 17];
    let result = drain_vector(input).expect("failed to drain vector into array");
    assert_eq!(result, expected_output);
}
