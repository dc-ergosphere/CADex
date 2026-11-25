//! Preserve the supplied decimal observations and identify their exact input bytes.
use crate::exact_decimal::parse_decimal;
use anyhow::{Context, Result, ensure};
use num_rational::BigRational;
use sha2::{Digest, Sha256};
use std::io::Read;
/// Retain every supplied decimal digit when checking an inclusive boundary.
pub(crate) fn measured(text: &str) -> Result<(BigRational, f64)> {
    let s = text.trim();
    ensure!(
        !s.is_empty() && s.len() <= 100,
        "Expected a finite decimal reading (up to 100 characters)"
    );
    let value = s.parse::<f64>().context("Expected a decimal reading")?;
    ensure!(value.is_finite(), "Reading must be finite");
    let exact = parse_decimal(s).context("Invalid reading digits or exponent")?;
    Ok((exact, value))
}
pub(crate) struct RecordedInput<R> {
    input: R,
    digest: Sha256,
}
impl<R: Read> Read for RecordedInput<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let count = self.input.read(buf)?;
        self.digest.update(&buf[..count]);
        Ok(count)
    }
}

impl<R> RecordedInput<R> {
    pub(crate) fn new(input: R) -> Self {
        Self {
            input,
            digest: Sha256::new(),
        }
    }
    pub(crate) fn sha256(self) -> String {
        format!("{:x}", self.digest.finalize())
    }
}
