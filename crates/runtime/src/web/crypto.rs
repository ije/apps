use crate::{jsc::payload::write, web::bytes};
use aes::cipher::{Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit, consts::U16};
use anyhow::{Context, Result, bail, ensure};
use ring::{
  aead, hmac,
  rand::{SecureRandom, SystemRandom},
  signature::{self, KeyPair},
};
use serde_json::{Value, json};

fn der<'a>(input: &mut &'a [u8], tag: u8) -> Result<&'a [u8]> {
  ensure!(input.len() >= 2 && input[0] == tag, "Invalid DER key");
  let mut length = usize::from(input[1]);
  let mut offset = 2;
  if length & 128 != 0 {
    let count = length & 127;
    ensure!(
      count > 0 && count <= 4 && input.len() >= 2 + count,
      "Invalid DER length"
    );
    length = 0;
    for &byte in &input[2..2 + count] {
      length = (length << 8) | usize::from(byte);
    }
    offset += count;
  }
  ensure!(input.len() >= offset + length, "Truncated DER key");
  let value = &input[offset..offset + length];
  *input = &input[offset + length..];
  Ok(value)
}

// CBC with PKCS #7 padding when `args[5]` is set, or CTR from byte `args[5]` with the counter in the low `args[6]` bits.
fn aes<C: BlockCipherEncrypt<BlockSize = U16> + BlockCipherDecrypt>(
  cipher: C,
  args: &Value,
  iv: [u8; 16],
  data: &mut Vec<u8>,
) -> Result<()> {
  if args[0] == "ctr" {
    let offset = args[5].as_u64().unwrap_or(0);
    let mask = u128::MAX >> (128 - args[6].as_u64().unwrap_or(128).clamp(1, 128));
    let (start, mut block, mut skip) = (
      u128::from_be_bytes(iv),
      u128::from(offset / 16),
      (offset % 16) as usize,
    );
    let (mut stream, mut at) = ([[0; 16]; 64], 0);
    while at < data.len() {
      for item in &mut stream {
        *item = (start & !mask | start.wrapping_add(block) & mask).to_be_bytes();
        block += 1;
      }
      cipher.encrypt_blocks(Array::cast_slice_from_core_mut(&mut stream));
      let keys = &stream.as_flattened()[skip..];
      let end = data.len().min(at + keys.len());
      data[at..end]
        .iter_mut()
        .zip(keys)
        .for_each(|(byte, key)| *byte ^= key);
      (at, skip) = (end, 0);
    }
    return Ok(());
  }
  let (decrypt, pad) = (args[4] == true, args[5] == true);
  if pad && !decrypt {
    let count = 16 - data.len() % 16;
    data.resize(data.len() + count, count as u8);
  }
  ensure!(
    data.len().is_multiple_of(16) && !(pad && decrypt && data.is_empty()),
    "wrong final block length"
  );
  let (blocks, _) = Array::<u8, U16>::slice_as_chunks_mut(data);
  if decrypt {
    let previous = blocks.to_vec();
    cipher.decrypt_blocks(blocks);
    for (block, chain) in blocks
      .iter_mut()
      .zip(std::iter::once(Array::from(iv)).chain(previous))
    {
      block
        .iter_mut()
        .zip(&chain)
        .for_each(|(byte, key)| *byte ^= key);
    }
  } else {
    let mut chain = Array::from(iv);
    for block in blocks {
      block
        .iter_mut()
        .zip(&chain)
        .for_each(|(byte, key)| *byte ^= key);
      cipher.encrypt_block(block);
      chain = *block;
    }
  }
  if pad && decrypt {
    let count = usize::from(data[data.len() - 1]);
    ensure!(
      (1..=16).contains(&count)
        && data[data.len() - count..]
          .iter()
          .all(|byte| usize::from(*byte) == count),
      "bad decrypt"
    );
    data.truncate(data.len() - count);
  }
  Ok(())
}

pub(crate) fn call(op: &str, args: &Value) -> Result<Value> {
  let rng = SystemRandom::new();
  match op {
    "generate" if args[0] == "ed25519" => {
      let mut seed = [0; 32];
      if args[1].is_null() {
        rng
          .fill(&mut seed)
          .map_err(|_| anyhow::anyhow!("Key generation failed"))?;
      } else {
        seed = bytes(&args[1])?
          .try_into()
          .map_err(|_| anyhow::anyhow!("Invalid Ed25519 key"))?;
      }
      let key = signature::Ed25519KeyPair::from_seed_unchecked(&seed)
        .map_err(|_| anyhow::anyhow!("Invalid Ed25519 key"))?;
      Ok(json!({"private":write(seed.to_vec()),"public":write(key.public_key().as_ref().to_vec())}))
    }
    "generate" => {
      let signing = if args[0] == "P-384" {
        &signature::ECDSA_P384_SHA384_FIXED_SIGNING
      } else {
        &signature::ECDSA_P256_SHA256_FIXED_SIGNING
      };
      let document = signature::EcdsaKeyPair::generate_pkcs8(signing, &rng)
        .map_err(|_| anyhow::anyhow!("Key generation failed"))?;
      let key = signature::EcdsaKeyPair::from_pkcs8(signing, document.as_ref(), &rng)
        .map_err(|_| anyhow::anyhow!("Invalid ECDSA key"))?;
      let mut outer = der(&mut document.as_ref(), 0x30)?;
      der(&mut outer, 2)?;
      der(&mut outer, 0x30)?;
      let mut octets = der(&mut outer, 4)?;
      let mut inner = der(&mut octets, 0x30)?;
      der(&mut inner, 2)?;
      let private = der(&mut inner, 4)?;
      Ok(
        json!({"private":write(private.to_vec()),"public":write(key.public_key().as_ref().to_vec())}),
      )
    }
    "sign" | "verify" => {
      let algorithm = args[0].as_str().context("Expected algorithm")?;
      let secret = bytes(&args[1])?;
      let public = bytes(&args[2])?;
      let data = bytes(&args[3])?;
      let signature = bytes(&args[4])?;
      let hash = args[5].as_str().unwrap_or("SHA-256");
      let p384 = public.len() == 97;
      if op == "verify" && algorithm != "HMAC" {
        let verification: &'static dyn signature::VerificationAlgorithm =
          match (algorithm, hash, p384) {
            ("ECDSA", "SHA-256", false) => &signature::ECDSA_P256_SHA256_FIXED,
            ("ECDSA", "SHA-384", true) => &signature::ECDSA_P384_SHA384_FIXED,
            ("ec", "SHA-256", false) => &signature::ECDSA_P256_SHA256_ASN1,
            ("ec", "SHA-384", false) => &signature::ECDSA_P256_SHA384_ASN1,
            ("ec", "SHA-256", true) => &signature::ECDSA_P384_SHA256_ASN1,
            ("ec", "SHA-384", true) => &signature::ECDSA_P384_SHA384_ASN1,
            ("ed25519", ..) => &signature::ED25519,
            ("rsa", "SHA-1", _) => &signature::RSA_PKCS1_1024_8192_SHA1_FOR_LEGACY_USE_ONLY,
            ("rsa", "SHA-256", _) => &signature::RSA_PKCS1_1024_8192_SHA256_FOR_LEGACY_USE_ONLY,
            ("rsa", "SHA-384", _) => &signature::RSA_PKCS1_2048_8192_SHA384,
            ("rsa", "SHA-512", _) => &signature::RSA_PKCS1_1024_8192_SHA512_FOR_LEGACY_USE_ONLY,
            ("rsa-pss", "SHA-256", _) => &signature::RSA_PSS_2048_8192_SHA256,
            ("rsa-pss", "SHA-384", _) => &signature::RSA_PSS_2048_8192_SHA384,
            ("rsa-pss", "SHA-512", _) => &signature::RSA_PSS_2048_8192_SHA512,
            _ => bail!("Unsupported signature algorithm: {algorithm} with {hash}"),
          };
        return Ok(json!(
          signature::UnparsedPublicKey::new(verification, public)
            .verify(&data, &signature)
            .is_ok()
        ));
      }
      let failed = |_| anyhow::anyhow!("Signing failed");
      match algorithm {
        "ECDSA" | "ec" => {
          let signing = match (algorithm, hash, p384) {
            ("ECDSA", "SHA-256", false) => &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            ("ECDSA", "SHA-384", true) => &signature::ECDSA_P384_SHA384_FIXED_SIGNING,
            ("ec", "SHA-256", false) => &signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            ("ec", "SHA-384", true) => &signature::ECDSA_P384_SHA384_ASN1_SIGNING,
            _ => {
              bail!("ECDSA signs P-256 keys with SHA-256 and P-384 keys with SHA-384")
            }
          };
          let key = signature::EcdsaKeyPair::from_private_key_and_public_key(
            signing, &secret, &public, &rng,
          )
          .map_err(|_| anyhow::anyhow!("Invalid ECDSA key"))?;
          return Ok(write(
            key.sign(&rng, &data).map_err(failed)?.as_ref().to_vec(),
          ));
        }
        "ed25519" => {
          let key = signature::Ed25519KeyPair::from_seed_and_public_key(&secret, &public)
            .map_err(|_| anyhow::anyhow!("Invalid Ed25519 key"))?;
          return Ok(write(key.sign(&data).as_ref().to_vec()));
        }
        "rsa" | "rsa-pss" => {
          let padding: &'static dyn signature::RsaEncoding = match (algorithm, hash) {
            ("rsa", "SHA-256") => &signature::RSA_PKCS1_SHA256,
            ("rsa", "SHA-384") => &signature::RSA_PKCS1_SHA384,
            ("rsa", "SHA-512") => &signature::RSA_PKCS1_SHA512,
            ("rsa-pss", "SHA-256") => &signature::RSA_PSS_SHA256,
            ("rsa-pss", "SHA-384") => &signature::RSA_PSS_SHA384,
            ("rsa-pss", "SHA-512") => &signature::RSA_PSS_SHA512,
            _ => bail!("RSA signs with SHA-256, SHA-384 or SHA-512"),
          };
          let key = signature::RsaKeyPair::from_der(&secret)
            .map_err(|error| anyhow::anyhow!("Invalid RSA key: {error}"))?;
          let mut output = vec![0; key.public().modulus_len()];
          key
            .sign(padding, &rng, &data, &mut output)
            .map_err(failed)?;
          return Ok(write(output));
        }
        _ => {}
      }
      ensure!(algorithm == "HMAC", "Unsupported signature algorithm");
      let hash = match hash {
        "SHA-1" => hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
        "SHA-256" => hmac::HMAC_SHA256,
        "SHA-384" => hmac::HMAC_SHA384,
        "SHA-512" => hmac::HMAC_SHA512,
        _ => bail!("Unsupported HMAC digest"),
      };
      let key = hmac::Key::new(hash, &secret);
      if op == "verify" {
        Ok(json!(hmac::verify(&key, &data, &signature).is_ok()))
      } else {
        Ok(write(hmac::sign(&key, &data).as_ref().to_vec()))
      }
    }
    "encrypt" | "decrypt" => {
      let key = bytes(&args[0])?;
      let iv = bytes(&args[1])?;
      let aad = bytes(&args[2])?;
      let mut data = bytes(&args[3])?;
      // Require a 16-byte tag. ring reads the last 16 bytes, so a shorter tag could authenticate a
      // truncated message.
      if op == "decrypt" && !args[4].is_null() {
        let tag = bytes(&args[4])?;
        ensure!(
          tag.len() == 16,
          "Invalid authentication tag length: {}",
          tag.len()
        );
        data.extend_from_slice(&tag);
      }
      let algorithm = match (args[5].as_str(), key.len()) {
        (Some("chacha20-poly1305"), 32) => &aead::CHACHA20_POLY1305,
        (None, 16) => &aead::AES_128_GCM,
        (None, 32) => &aead::AES_256_GCM,
        _ => bail!("Invalid key length"),
      };
      let key = aead::LessSafeKey::new(
        aead::UnboundKey::new(algorithm, &key).map_err(|_| anyhow::anyhow!("Invalid AES key"))?,
      );
      let nonce = aead::Nonce::try_assume_unique_for_key(&iv)
        .map_err(|_| anyhow::anyhow!("The IV must be 12 bytes"))?;
      let aad = aead::Aad::from(aad);
      if op == "encrypt" {
        key
          .seal_in_place_append_tag(nonce, aad, &mut data)
          .map_err(|_| anyhow::anyhow!("Encryption failed"))?;
      } else {
        let size = key
          .open_in_place(nonce, aad, &mut data)
          .map_err(|_| anyhow::anyhow!("Authentication failed"))?
          .len();
        data.truncate(size);
      }
      Ok(write(data))
    }
    "aes" => {
      let key = bytes(&args[1])?;
      let iv: [u8; 16] = bytes(&args[2])?
        .try_into()
        .map_err(|_| anyhow::anyhow!("Invalid initialization vector"))?;
      let mut data = bytes(&args[3])?;
      match key.len() {
        16 => aes(aes::Aes128::new_from_slice(&key)?, args, iv, &mut data)?,
        24 => aes(aes::Aes192::new_from_slice(&key)?, args, iv, &mut data)?,
        32 => aes(aes::Aes256::new_from_slice(&key)?, args, iv, &mut data)?,
        _ => bail!("Invalid key length"),
      }
      Ok(write(data))
    }
    "chacha20" => {
      use chacha20::cipher::{KeyIvInit, StreamCipher, StreamCipherSeek};
      let mut data = bytes(&args[2])?;
      let mut cipher = chacha20::ChaCha20::new_from_slices(&bytes(&args[0])?, &bytes(&args[1])?)
        .map_err(|_| anyhow::anyhow!("Invalid key length"))?;
      // The AEAD keeps block 0 for the Poly1305 key.
      cipher.seek(64 + args[3].as_u64().unwrap_or(0));
      cipher.apply_keystream(&mut data);
      Ok(write(data))
    }
    "pbkdf2" | "hkdf" => crate::node::system::call(op, args),
    _ => bail!("Unsupported crypto operation: {op}"),
  }
}
