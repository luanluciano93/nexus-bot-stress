/// RSA encryption for Tibia login packets (1024-bit, raw/no-padding)
///
/// The client encrypts a 128-byte block using the server's public key.
/// The server decrypts using its private key.
/// For stress bots, we only need **encryption** with the public key.
use num_bigint::BigUint;

/// Standard OpenTibia / Crystal Server RSA public key parameters.
/// Modulus n = p * q (same key as Crystal's `key.pem`).
const CRYSTAL_RSA_P: &str = "14299623962416399520070177382898895550795403345466153217470516082934737582776038882967213386204600674145392845853859217990626450972452084065728686565928113";
const CRYSTAL_RSA_Q: &str = "7630979195970404721891201847792002125535401292779123937207447574596692788513647179235335529307251350570728407373705564708871762033017096809910315212884101";
const RSA_EXPONENT: u32 = 65537;

pub struct RsaEncryptor {
    n: BigUint,
    e: BigUint,
}

impl RsaEncryptor {
    pub fn new() -> Self {
        let p = CRYSTAL_RSA_P.parse::<BigUint>().unwrap();
        let q = CRYSTAL_RSA_Q.parse::<BigUint>().unwrap();
        let n = &p * &q;
        let e = BigUint::from(RSA_EXPONENT);
        Self { n, e }
    }

    /// Encrypt a 128-byte block using RSA raw (no padding).
    /// Input must be exactly 128 bytes.
    /// Returns 128 bytes of ciphertext.
    pub fn encrypt(&self, plaintext: &[u8; 128]) -> [u8; 128] {
        // Convert plaintext to big-endian BigUint
        let m = BigUint::from_bytes_be(plaintext);

        // c = m^e mod n
        let c = m.modpow(&self.e, &self.n);

        // Convert back to 128 bytes (big-endian, zero-padded)
        let c_bytes = c.to_bytes_be();
        let mut result = [0u8; 128];
        let offset = 128 - c_bytes.len();
        result[offset..].copy_from_slice(&c_bytes);
        result
    }
}

impl Default for RsaEncryptor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rsa_encrypt_produces_128_bytes() {
        let rsa = RsaEncryptor::new();
        let mut input = [0u8; 128];
        input[0] = 0; // First byte must be 0 for Tibia protocol
        input[1] = 0x42;
        let output = rsa.encrypt(&input);
        assert_eq!(output.len(), 128);
        // Encrypted should differ from plaintext
        assert_ne!(&output[..], &input[..]);
    }

    #[test]
    fn modulus_is_correct_size() {
        let p = CRYSTAL_RSA_P.parse::<BigUint>().unwrap();
        let q = CRYSTAL_RSA_Q.parse::<BigUint>().unwrap();
        let n = &p * &q;
        let n_bytes = n.to_bytes_be();
        assert_eq!(
            n_bytes.len(),
            128,
            "RSA modulus should be 1024 bits (128 bytes)"
        );
    }
}
