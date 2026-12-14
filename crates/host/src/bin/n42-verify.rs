//! Offline CPU verifier. No caller-supplied program ID, RPC or prover.
use anyhow::{Result, ensure};
use bincode::Options;
use risc0_zkvm::{InnerReceipt, Receipt, VerifierContext, sha::Digest};
use std::io::{self, Read};

const LIMIT: u64 = 8 << 20;

fn verify(bytes: &[u8], id: Digest) -> Result<[u8; 32]> {
    ensure!(bytes.len() as u64 <= LIMIT, "oversize");
    let receipt: Receipt = bincode::options()
        .with_fixint_encoding()
        .with_limit(LIMIT)
        .reject_trailing_bytes()
        .deserialize(bytes)?;
    ensure!(
        matches!(receipt.inner, InnerReceipt::Composite(_) | InnerReceipt::Succinct(_)),
        "unsupported receipt"
    );
    ensure!(receipt.journal.bytes.len() == 32, "invalid journal length");
    receipt.verify_with_context(&VerifierContext::default().with_dev_mode(false), id)?;
    Ok(receipt.journal.bytes.try_into().unwrap())
}

fn run() -> Result<()> {
    let id = Digest::from(guests::N42_ETHDEV_ID);
    ensure!(id != Digest::ZERO, "invalid image");
    if std::env::args().nth(1).as_deref() == Some("--image-id") {
        ensure!(risc0_zkvm::compute_image_id(guests::N42_ETHDEV_ELF)? == id, "invalid build");
        println!("{id}");
        return Ok(());
    }
    let mut bytes = Vec::new();
    io::stdin().take(LIMIT + 1).read_to_end(&mut bytes)?;
    let journal = verify(&bytes, id)?;
    println!(
        "{}",
        serde_json::json!({"v":1,"image":id.to_string(),"journal":alloy::hex::encode(journal)})
    );
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("{err}");
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use risc0_zkvm::{FakeReceipt, ReceiptClaim};

    #[test]
    fn fake_is_never_admissible() {
        let id = Digest::from(guests::N42_ETHDEV_ID);
        let claim = ReceiptClaim::ok(id, vec![0u8; 32]);
        let receipt = Receipt::new(InnerReceipt::Fake(FakeReceipt::new(claim)), vec![0; 32]);
        assert!(verify(&bincode::serialize(&receipt).unwrap(), id).is_err());
    }

    #[test]
    fn invalid_framing() {
        assert!(verify(&[], Digest::ZERO).is_err());
        assert!(verify(&[255; 8], Digest::ZERO).is_err());
        assert!(verify(&vec![0; LIMIT as usize + 1], Digest::ZERO).is_err());
    }

    // Run by the integration script with freshly proved inputs.
    #[test]
    #[ignore = "requires a real Receipt"]
    fn genuine_receipt_wrong_id_and_journal() {
        let raw = std::fs::read(std::env::var_os("N42_TEST_RECEIPT").unwrap()).unwrap();
        let id = Digest::from(guests::N42_ETHDEV_ID);
        assert!(verify(&raw, id).is_ok());
        assert!(verify(&raw, Digest::ZERO).is_err());
        assert!(verify(&raw[..raw.len() - 1], id).is_err());
        let mut changed: Receipt = bincode::deserialize(&raw).unwrap();
        changed.journal.bytes[0] ^= 1;
        assert!(verify(&bincode::serialize(&changed).unwrap(), id).is_err());
        let mut extra = raw;
        extra.push(0);
        assert!(verify(&extra, id).is_err());
    }
}
