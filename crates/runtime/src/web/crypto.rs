use crate::{jsc::payload::write, web::bytes};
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

// AES through the system library where there is one. `ctr` XORs the keystream of a full 128-bit counter from
// `counter`, starting `skip` bytes into its first block.
#[cfg(target_os = "macos")]
mod os {
  use anyhow::{Result, ensure};
  use std::ffi::c_void;
  unsafe extern "C" {
    fn CCCryptorCreateWithMode(
      op: u32,
      mode: u32,
      algorithm: u32,
      padding: u32,
      iv: *const u8,
      key: *const u8,
      key_length: usize,
      tweak: *const u8,
      tweak_length: usize,
      rounds: i32,
      options: u32,
      cryptor: *mut *mut c_void,
    ) -> i32;
    fn CCCryptorUpdate(
      cryptor: *mut c_void,
      input: *const u8,
      length: usize,
      output: *mut u8,
      available: usize,
      moved: *mut usize,
    ) -> i32;
    fn CCCryptorRelease(cryptor: *mut c_void) -> i32;
  }
  fn run(key: &[u8], iv: &[u8; 16], mode: u32, decrypt: bool, parts: [&mut [u8]; 2]) -> Result<()> {
    let mut cryptor = std::ptr::null_mut();
    // kCCAlgorithmAES, ccNoPadding, and kCCModeOptionCTR_BE for CTR.
    let status = unsafe {
      CCCryptorCreateWithMode(
        u32::from(decrypt),
        mode,
        0,
        0,
        iv.as_ptr(),
        key.as_ptr(),
        key.len(),
        std::ptr::null(),
        0,
        0,
        if mode == 4 { 2 } else { 0 },
        &mut cryptor,
      )
    };
    ensure!(status == 0, "AES failed");
    let mut status = 0;
    for part in parts {
      let mut moved = 0;
      if status == 0 && !part.is_empty() {
        status = unsafe {
          CCCryptorUpdate(
            cryptor,
            part.as_ptr(),
            part.len(),
            part.as_mut_ptr(),
            part.len(),
            &mut moved,
          )
        };
      }
    }
    unsafe { CCCryptorRelease(cryptor) };
    ensure!(status == 0, "AES failed");
    Ok(())
  }
  pub(super) fn cbc(key: &[u8], iv: &[u8; 16], decrypt: bool, data: &mut [u8]) -> Result<()> {
    run(key, iv, 2, decrypt, [data, &mut []])
  }
  pub(super) fn ctr(key: &[u8], counter: &[u8; 16], skip: usize, data: &mut [u8]) -> Result<()> {
    run(key, counter, 4, false, [&mut [0; 16][..skip], data])
  }
}

#[cfg(not(target_os = "macos"))]
mod os {
  #[cfg(target_os = "linux")]
  use aes::cipher::{Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
  use anyhow::Result;
  #[cfg(target_os = "linux")]
  fn with<T>(key: &[u8], run: impl FnOnce(&dyn Fn(&mut [u8], bool)) -> T) -> Result<T> {
    macro_rules! each {
      ($cipher:ty) => {{
        let cipher = <$cipher>::new_from_slice(key)?;
        run(&|data: &mut [u8], decrypt: bool| {
          let (blocks, _) = Array::slice_as_chunks_mut(data);
          if decrypt {
            cipher.decrypt_blocks(blocks)
          } else {
            cipher.encrypt_blocks(blocks)
          }
        })
      }};
    }
    Ok(match key.len() {
      16 => each!(aes::Aes128),
      24 => each!(aes::Aes192),
      _ => each!(aes::Aes256),
    })
  }
  #[cfg(target_os = "linux")]
  pub(super) fn cbc(key: &[u8], iv: &[u8; 16], decrypt: bool, data: &mut [u8]) -> Result<()> {
    with(key, |ecb| {
      let mut chain = *iv;
      for block in data.as_chunks_mut::<16>().0 {
        let saved = *block;
        if !decrypt {
          block
            .iter_mut()
            .zip(&chain)
            .for_each(|(byte, key)| *byte ^= key);
        }
        ecb(block, decrypt);
        if decrypt {
          block
            .iter_mut()
            .zip(&chain)
            .for_each(|(byte, key)| *byte ^= key);
          chain = saved;
        } else {
          chain = *block;
        }
      }
    })
  }

  #[cfg(windows)]
  mod bcrypt {
    use anyhow::{Result, ensure};
    use std::ffi::c_void;
    #[link(name = "bcrypt")]
    unsafe extern "system" {
      fn BCryptOpenAlgorithmProvider(
        algorithm: *mut *mut c_void,
        id: *const u16,
        implementation: *const u16,
        flags: u32,
      ) -> i32;
      fn BCryptSetProperty(
        object: *mut c_void,
        property: *const u16,
        input: *const u8,
        size: u32,
        flags: u32,
      ) -> i32;
      fn BCryptGenerateSymmetricKey(
        algorithm: *mut c_void,
        key: *mut *mut c_void,
        object: *mut u8,
        object_size: u32,
        secret: *const u8,
        secret_size: u32,
        flags: u32,
      ) -> i32;
      fn BCryptEncrypt(
        key: *mut c_void,
        input: *const u8,
        input_size: u32,
        padding: *const c_void,
        iv: *mut u8,
        iv_size: u32,
        output: *mut u8,
        output_size: u32,
        result: *mut u32,
        flags: u32,
      ) -> i32;
      fn BCryptDecrypt(
        key: *mut c_void,
        input: *const u8,
        input_size: u32,
        padding: *const c_void,
        iv: *mut u8,
        iv_size: u32,
        output: *mut u8,
        output_size: u32,
        result: *mut u32,
        flags: u32,
      ) -> i32;
      fn BCryptDestroyKey(key: *mut c_void) -> i32;
      fn BCryptCloseAlgorithmProvider(algorithm: *mut c_void, flags: u32) -> i32;
    }
    fn wide(text: &str) -> Vec<u16> {
      text.encode_utf16().chain([0]).collect()
    }
    // An AES key with the chaining mode `mode`. The provider and key are made once for all the runs of a call.
    pub(super) struct Key(*mut c_void, *mut c_void);
    impl Key {
      pub(super) fn new(key: &[u8], mode: &str) -> Result<Self> {
        let mode = wide(mode);
        let mut this = Key(std::ptr::null_mut(), std::ptr::null_mut());
        let mut status = unsafe {
          BCryptOpenAlgorithmProvider(&mut this.0, wide("AES").as_ptr(), std::ptr::null(), 0)
        };
        if status >= 0 {
          status = unsafe {
            BCryptSetProperty(
              this.0,
              wide("ChainingMode").as_ptr(),
              mode.as_ptr().cast(),
              (mode.len() * 2) as u32,
              0,
            )
          };
        }
        if status >= 0 {
          status = unsafe {
            BCryptGenerateSymmetricKey(
              this.0,
              &mut this.1,
              std::ptr::null_mut(),
              0,
              key.as_ptr(),
              key.len() as u32,
              0,
            )
          };
        }
        ensure!(status >= 0, "AES failed");
        Ok(this)
      }
      // Runs `data` through the key, with `iv` for CBC. `output` is scratch space.
      pub(super) fn run(
        &self,
        iv: Option<[u8; 16]>,
        decrypt: bool,
        data: &mut [u8],
        output: &mut Vec<u8>,
      ) -> Result<()> {
        if data.is_empty() {
          return Ok(());
        }
        let (mut iv, mut done) = (iv, 0);
        output.resize(data.len(), 0);
        let (iv_pointer, iv_size) = iv
          .as_mut()
          .map_or((std::ptr::null_mut(), 0), |iv| (iv.as_mut_ptr(), 16));
        let status = unsafe {
          (if decrypt {
            BCryptDecrypt
          } else {
            BCryptEncrypt
          })(
            self.1,
            data.as_ptr(),
            data.len() as u32,
            std::ptr::null(),
            iv_pointer,
            iv_size,
            output.as_mut_ptr(),
            data.len() as u32,
            &mut done,
            0,
          )
        };
        ensure!(status >= 0, "AES failed");
        data.copy_from_slice(&output[..data.len()]);
        Ok(())
      }
    }
    impl Drop for Key {
      fn drop(&mut self) {
        unsafe {
          if !self.1.is_null() {
            BCryptDestroyKey(self.1);
          }
          if !self.0.is_null() {
            BCryptCloseAlgorithmProvider(self.0, 0);
          }
        }
      }
    }
  }
  #[cfg(windows)]
  fn with<T>(key: &[u8], run: impl FnOnce(&dyn Fn(&mut [u8], bool)) -> T) -> Result<T> {
    let cipher = bcrypt::Key::new(key, "ChainingModeECB")?;
    let (failed, output) = (
      std::cell::Cell::new(false),
      std::cell::RefCell::new(Vec::new()),
    );
    let result = run(&|data: &mut [u8], decrypt: bool| {
      failed.set(
        failed.get()
          | cipher
            .run(None, decrypt, data, &mut output.borrow_mut())
            .is_err(),
      )
    });
    anyhow::ensure!(!failed.get(), "AES failed");
    Ok(result)
  }
  #[cfg(windows)]
  pub(super) fn cbc(key: &[u8], iv: &[u8; 16], decrypt: bool, data: &mut [u8]) -> Result<()> {
    bcrypt::Key::new(key, "ChainingModeCBC")?.run(Some(*iv), decrypt, data, &mut Vec::new())
  }

  pub(super) fn ctr(key: &[u8], counter: &[u8; 16], skip: usize, data: &mut [u8]) -> Result<()> {
    with(key, |ecb| {
      let (start, mut block, mut at, mut skip) = (u128::from_be_bytes(*counter), 0u128, 0, skip);
      let mut stream = [0; 4096];
      while at < data.len() {
        for item in stream.as_chunks_mut::<16>().0 {
          *item = start.wrapping_add(block).to_be_bytes();
          block += 1;
        }
        ecb(&mut stream, false);
        let keys = &stream[skip..];
        let end = data.len().min(at + keys.len());
        data[at..end]
          .iter_mut()
          .zip(keys)
          .for_each(|(byte, key)| *byte ^= key);
        (at, skip) = (end, 0);
      }
    })
  }
}

// CBC with PKCS #7 padding when `args[5]` is set, after the bytes of `args[7]`. Or CTR from byte `args[5]`, with the
// counter in the low `args[6]` bits.
fn aes(args: &Value) -> Result<Vec<u8>> {
  let key = bytes(&args[1])?;
  ensure!(matches!(key.len(), 16 | 24 | 32), "Invalid key length");
  let iv: [u8; 16] = bytes(&args[2])?
    .try_into()
    .map_err(|_| anyhow::anyhow!("Invalid initialization vector"))?;
  let mut data = if args[7].is_null() {
    Vec::new()
  } else {
    bytes(&args[7])?
  };
  match crate::jsc::payload::slice(&args[3]) {
    Some(input) => data.extend_from_slice(input?),
    None => data.extend(bytes(&args[3])?),
  }
  if args[0] == "ctr" {
    let offset = args[5].as_u64().unwrap_or(0);
    let mask = u128::MAX >> (128 - args[6].as_u64().unwrap_or(128).clamp(1, 128));
    let start = u128::from_be_bytes(iv);
    let (mut block, mut skip, mut at) = (u128::from(offset / 16), (offset % 16) as usize, 0);
    // The counter wraps in its low bits, and CommonCrypto carries only in the low 64 bits, so each run up to a
    // wrap starts again from the counter at that point.
    while at < data.len() {
      let counter = start & !mask | start.wrapping_add(block) & mask;
      let room = (mask - (counter & mask))
        .min(u128::from(u64::MAX - counter as u64))
        .saturating_add(1);
      let end = usize::try_from(room.saturating_mul(16)).map_or(data.len(), |size| {
        data.len().min(at.saturating_add(size) - skip)
      });
      os::ctr(&key, &counter.to_be_bytes(), skip, &mut data[at..end])?;
      block += (skip + end - at).div_ceil(16) as u128;
      (at, skip) = (end, 0);
    }
    return Ok(data);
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
  os::cbc(&key, &iv, decrypt, &mut data)?;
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
  Ok(data)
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
    "aes" => Ok(write(aes(args)?)),
    "pbkdf2" | "hkdf" => crate::node::system::call(op, args),
    _ => bail!("Unsupported crypto operation: {op}"),
  }
}
