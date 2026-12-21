use anchor_client::CommitmentConfig;
use anyhow::{anyhow, Result};
use solana_client::{
    client_error::ClientErrorKind,
    rpc_client::RpcClient,
    rpc_config::RpcSendTransactionConfig,
    rpc_request::{RpcError, RpcRequest},
    rpc_response::{RpcResult, RpcSimulateTransactionResult},
};
use solana_sdk::{
    account::Account, program_pack::Pack as TokenPack, pubkey::Pubkey, signature::Signature,
    transaction::Transaction,
};
use std::convert::Into;

pub fn simulate_transaction(
    client: &RpcClient,
    transaction: &Transaction,
    sig_verify: bool,
    cfg: CommitmentConfig,
) -> RpcResult<RpcSimulateTransactionResult> {
    let serialized_encoded = bs58::encode(bincode::serialize(transaction).unwrap()).into_string();
    client.send(
        RpcRequest::SimulateTransaction,
        serde_json::json!([serialized_encoded, {
            "sigVerify": sig_verify, "commitment": cfg.commitment
        }]),
    )
}

/// Send once and reconcile an ambiguous response using the original signature.
/// All CLI commands sign with a recent blockhash.
pub fn send_txn(
    client: &RpcClient,
    txn: &Transaction,
    rpc_retries: Option<usize>,
) -> Result<Signature> {
    let signature = *txn
        .signatures
        .first()
        .ok_or_else(|| anyhow!("missing transaction signature"))?;
    let blockhash = &txn.message.recent_blockhash;
    let commitment = CommitmentConfig::confirmed();
    let result = client
        .send_transaction_with_config(
            txn,
            RpcSendTransactionConfig {
                skip_preflight: true,
                max_retries: rpc_retries,
                ..RpcSendTransactionConfig::default()
            },
        )
        .and_then(|_| client.confirm_transaction_with_spinner(&signature, blockhash, commitment));

    let error = match result {
        Ok(()) => return Ok(signature),
        Err(err) if err.get_transaction_error().is_some() => {
            return Err(anyhow!("transaction {signature} failed: {err}"));
        }
        // A signature mismatch is an RpcRequestError. Never let a second
        // response from the same node override a possible mismatch.
        Err(err)
            if matches!(
                err.kind(),
                ClientErrorKind::RpcError(RpcError::RpcRequestError(_))
            ) =>
        {
            return Err(anyhow!(
                "check transaction {signature} with another RPC before retrying: {err}"
            ));
        }
        Err(err) => err,
    };

    // The node may have accepted the transaction before the connection failed.
    match client.get_signature_status_with_commitment(&signature, commitment) {
        Ok(Some(Ok(()))) => return Ok(signature),
        Ok(Some(Err(err))) => return Err(anyhow!("transaction {signature} failed: {err}")),
        Ok(None) | Err(_) => {}
    }
    let validity = match client.is_blockhash_valid(blockhash, CommitmentConfig::processed()) {
        Ok(true) => "blockhash is still valid",
        Ok(false) => "blockhash is no longer valid",
        Err(_) => "blockhash validity is unknown",
    };
    Err(anyhow!(
        "could not confirm transaction {signature} ({validity}). Check its status before retrying: {error}"
    ))
}

pub fn get_token_account<T: TokenPack>(client: &RpcClient, addr: &Pubkey) -> Result<T> {
    let account = client
        .get_account_with_commitment(addr, CommitmentConfig::processed())?
        .value
        .map_or(Err(anyhow!("Account not found")), Ok)?;
    T::unpack_from_slice(&account.data).map_err(Into::into)
}

pub fn get_multiple_accounts(
    client: &RpcClient,
    pubkeys: &[Pubkey],
) -> Result<Vec<Option<Account>>> {
    Ok(client.get_multiple_accounts(pubkeys)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Opts, RaydiumCpCommands};
    use clap::Parser;
    use serde_json::json;
    use solana_sdk::{
        hash::Hash,
        signature::{Keypair, Signer},
    };
    use std::collections::HashMap;

    fn signed_transaction() -> Transaction {
        let payer = Keypair::new();
        Transaction::new_signed_with_payer(
            &[],
            Some(&payer.pubkey()),
            &[&payer],
            Hash::new_unique(),
        )
    }

    fn response(value: serde_json::Value) -> serde_json::Value {
        json!({
            "context": { "slot": 1 },
            "value": value,
        })
    }

    fn failed_submission(outcome: &str, blockhash_valid: bool) -> RpcClient {
        let mut mocks = HashMap::new();
        mocks.insert(RpcRequest::SendTransaction, serde_json::Value::Null);
        mocks.insert(
            RpcRequest::IsBlockhashValid,
            response(json!(blockhash_valid)),
        );
        RpcClient::new_mock_with_mocks(outcome, mocks)
    }

    #[test]
    fn checks_the_local_signature_after_a_malformed_send_response() {
        let tx = signed_transaction();
        let mocks = HashMap::from([(RpcRequest::SendTransaction, json!("invalid signature"))]);
        let client = RpcClient::new_mock_with_mocks("succeeds", mocks);
        assert_eq!(send_txn(&client, &tx, None).unwrap(), tx.signatures[0]);
    }

    #[test]
    fn rejects_a_mismatched_rpc_signature_even_if_the_node_reports_success() {
        let tx = signed_transaction();
        let err = send_txn(&RpcClient::new_mock("malicious"), &tx, None).unwrap_err();
        assert!(err.to_string().contains("mismatched signature"));
    }

    #[test]
    fn returns_the_original_signature_on_confirmation_or_recovery() {
        let tx = signed_transaction();
        let normal = RpcClient::new_mock("succeeds");
        let lost_response = failed_submission("succeeds", true);
        for client in [normal, lost_response] {
            assert_eq!(send_txn(&client, &tx, Some(2)).unwrap(), tx.signatures[0]);
        }
    }

    #[test]
    fn unknown_outcome_includes_the_signature_and_blockhash_status() {
        let tx = signed_transaction();
        for (valid, expected) in [(true, "still valid"), (false, "no longer valid")] {
            let client = failed_submission("sig_not_found", valid);
            let error = send_txn(&client, &tx, Some(0)).unwrap_err().to_string();
            assert!(error.contains(&tx.signatures[0].to_string()), "{error}");
            assert!(error.contains(expected), "{error}");
        }
    }

    #[test]
    fn preserves_an_explicit_failure() {
        let tx = signed_transaction();
        for client in [
            RpcClient::new_mock("account_in_use"),
            failed_submission("account_in_use", true),
        ] {
            let error = send_txn(&client, &tx, None).unwrap_err().to_string();
            assert!(error.contains(&tx.signatures[0].to_string()), "{error}");
            assert!(error.to_lowercase().contains("in use"), "{error}");
        }
    }

    #[test]
    fn parses_the_optional_retry_limit_without_changing_subcommands() {
        let default = Opts::try_parse_from(["client", "decode-event", "deadbeef"]).unwrap();
        assert_eq!(default.max_retries, None);
        let parsed =
            Opts::try_parse_from(["client", "--max-retries", "3", "decode-event", "deadbeef"])
                .unwrap();
        assert_eq!(parsed.max_retries, Some(3));
        assert!(matches!(
            parsed.command,
            RaydiumCpCommands::DecodeEvent { .. }
        ));
    }
}
