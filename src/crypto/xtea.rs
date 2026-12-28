//! XTEA cipher - 32 rounds, delta = 0x9E3779B9
//! Compatible with both Crystal Server and TibiaTrace implementations.

const DELTA: u32 = 0x9E3779B9;
const ROUNDS: usize = 32;

pub fn encrypt(data: &mut [u8], key: &[u32; 4]) {
    assert!(
        data.len().is_multiple_of(8),
        "XTEA encrypt: length must be multiple of 8"
    );

    for chunk in data.chunks_exact_mut(8) {
        let mut v0 = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let mut v1 = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        let mut sum: u32 = 0;

        for _ in 0..ROUNDS {
            v0 = v0.wrapping_add(
                (((v1 << 4) ^ (v1 >> 5)).wrapping_add(v1))
                    ^ (sum.wrapping_add(key[(sum & 3) as usize])),
            );
            sum = sum.wrapping_add(DELTA);
            v1 = v1.wrapping_add(
                (((v0 << 4) ^ (v0 >> 5)).wrapping_add(v0))
                    ^ (sum.wrapping_add(key[((sum >> 11) & 3) as usize])),
            );
        }

        chunk[0..4].copy_from_slice(&v0.to_le_bytes());
        chunk[4..8].copy_from_slice(&v1.to_le_bytes());
    }
}

pub fn decrypt(data: &mut [u8], key: &[u32; 4]) {
    assert!(
        data.len().is_multiple_of(8),
        "XTEA decrypt: length must be multiple of 8"
    );

    for chunk in data.chunks_exact_mut(8) {
        let mut v0 = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let mut v1 = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        let mut sum: u32 = DELTA.wrapping_mul(ROUNDS as u32);

        for _ in 0..ROUNDS {
            v1 = v1.wrapping_sub(
                (((v0 << 4) ^ (v0 >> 5)).wrapping_add(v0))
                    ^ (sum.wrapping_add(key[((sum >> 11) & 3) as usize])),
            );
            sum = sum.wrapping_sub(DELTA);
            v0 = v0.wrapping_sub(
                (((v1 << 4) ^ (v1 >> 5)).wrapping_add(v1))
                    ^ (sum.wrapping_add(key[(sum & 3) as usize])),
            );
        }

        chunk[0..4].copy_from_slice(&v0.to_le_bytes());
        chunk[4..8].copy_from_slice(&v1.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let key = [0x12345678, 0x9ABCDEF0, 0x13579BDF, 0x2468ACE0];
        let original = b"HelloXTE".to_owned();
        let mut data = original;
        encrypt(&mut data, &key);
        assert_ne!(&data, b"HelloXTE");
        decrypt(&mut data, &key);
        assert_eq!(&data, b"HelloXTE");
    }
}
