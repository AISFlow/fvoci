//! Digests as they are written down: in lowercase hexadecimal, two digits a byte.

use sha2::{Digest as _, Sha256};

/// The lowercase hexadecimal digit of each nibble.
const DIGITS: &[u8; 16] = b"0123456789abcdef";

/// `bytes` in lowercase hexadecimal, two digits a byte.
#[must_use]
pub fn lower_hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        hex.push(char::from(DIGITS[usize::from(byte >> 4)]));
        hex.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    hex
}

/// The SHA-256 digest of `bytes`, in lowercase hexadecimal: 64 digits.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    lower_hex(&Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_are_two_lowercase_digits_each() {
        assert_eq!(lower_hex(&[0x00, 0x0f, 0xa0, 0xff]), "000fa0ff");
        assert_eq!(lower_hex(&[]), "");
        let every: Vec<u8> = (0..=u8::MAX).collect();
        let written: Vec<String> = every.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(
            lower_hex(&every),
            written.concat(),
            "every byte as `{{:02x}}` writes it"
        );
    }

    #[test]
    fn the_sha256_of_bytes_is_as_fips_180_tells_it() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
