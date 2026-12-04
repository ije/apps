use crate::node::system::Codec;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
  collections::HashMap,
  time::{Instant, SystemTime, UNIX_EPOCH},
};

// The most output of one `compression.write`. JavaScript calls again while a call returns this much.
const LIMIT: usize = 1 << 20;

pub struct State {
  origin: Instant,
  epoch: f64,
  next_id: u64,
  codecs: HashMap<u64, (Codec, bool)>,
}

impl Default for State {
  fn default() -> Self {
    Self {
      origin: Instant::now(),
      epoch: SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        * 1000.,
      next_id: 0,
      codecs: HashMap::new(),
    }
  }
}

impl State {
  pub fn call(&mut self, op: &str, args: &Value) -> Result<Value> {
    match op {
      "time" => Ok(
        json!({"version": crate::VERSION, "platform": if cfg!(target_os = "macos") { "MacIntel".to_owned() } else if cfg!(target_os = "windows") { "Win32".to_owned() } else { format!("Linux {}", std::env::consts::ARCH) }, "origin": self.epoch, "now": self.origin.elapsed().as_secs_f64() * 1000.}),
      ),
      "compression.new" => {
        let format = args[0].as_str().context("Expected compression format")?;
        ensure!(
          matches!(format, "gzip" | "deflate" | "deflate-raw"),
          "Invalid compression format"
        );
        let mut codec = Codec::new(format, args[1] == true, None, None, None)?;
        // As in browsers, data after the end of a gzip stream is an error, not a next member.
        if let Codec::Decode(_, members, _) = &mut codec {
          *members = false;
        }
        self.next_id += 1;
        self.codecs.insert(self.next_id, (codec, false));
        Ok(json!(self.next_id))
      }
      // Reads all the input, or stops when the output has `LIMIT` bytes.
      "compression.write" => {
        let id = args[0].as_u64().context("Expected compression ID")?;
        let bytes = crate::node::bytes(&args[1])?;
        let finish = args[2] == true;
        let (codec, ended) = self
          .codecs
          .get_mut(&id)
          .context("Compression stream is closed")?;
        ensure!(!*ended || bytes.is_empty(), "Trailing compressed data");
        let (output, read) = codec.write(bytes, if finish { 4 } else { 0 }, ended, LIMIT)?;
        ensure!(!*ended || read == bytes.len(), "Trailing compressed data");
        ensure!(
          !finish || *ended || read > 0 || !output.is_empty(),
          "Incomplete compressed data"
        );
        Ok(json!({"read": read, "bytes": crate::jsc::payload::write(output), "done": *ended}))
      }
      "compression.close" => {
        self
          .codecs
          .remove(&args[0].as_u64().context("Expected compression ID")?);
        Ok(Value::Null)
      }
      _ => bail!("Unknown platform operation: {op}"),
    }
  }
}
