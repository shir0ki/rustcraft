//! Zero-dependency pure-Rust cryptography for Minecraft Java Edition Online-Mode
//! encryption (`1.21.4` – `26.4.1`):
//! - **AES-128 / CFB-8** symmetric stream cipher (FIPS-197)
//! - **SHA-1 + Mojang signed two's-complement hex digest** (`mojang_server_hash`)
//! - **X.509 SubjectPublicKeyInfo DER parser** + **RSA PKCS#1 v1.5** encryption
//!
//! Zero C dependencies (`no aws-lc-sys`, `no openssl-sys`), cross-compiles cleanly
//! to Linux, Windows (`mingw`), macOS, and Android (`aarch64`).

use crate::ProtoError;

// ============================================================================
// 1. FIPS-197 AES-128 + CFB-8 Stream Mode
// ============================================================================

#[rustfmt::skip]
const SBOX: [u8; 256] = [
    0x63,0x7c,0x77,0x7b,0xf2,0x6b,0x6f,0xc5,0x30,0x01,0x67,0x2b,0xfe,0xd7,0xab,0x76,
    0xca,0x82,0xc9,0x7d,0xfa,0x59,0x47,0xf0,0xad,0xd4,0xa2,0xaf,0x9c,0xa4,0x72,0xc0,
    0xb7,0xfd,0x93,0x26,0x36,0x3f,0xf7,0xcc,0x34,0xa5,0xe5,0xf1,0x71,0xd8,0x31,0x15,
    0x04,0xc7,0x23,0xc3,0x18,0x96,0x05,0x9a,0x07,0x12,0x80,0xe2,0xeb,0x27,0xb2,0x75,
    0x09,0x83,0x2c,0x1a,0x1b,0x6e,0x5a,0xa0,0x52,0x3b,0xd6,0xb3,0x29,0xe3,0x2f,0x84,
    0x53,0xd1,0x00,0xed,0x20,0xfc,0xb1,0x5b,0x6a,0xcb,0xbe,0x39,0x4a,0x4c,0x58,0xcf,
    0xd0,0xef,0xaa,0xfb,0x43,0x4d,0x33,0x85,0x45,0xf9,0x02,0x7f,0x50,0x3c,0x9f,0xa8,
    0x51,0xa3,0x40,0x8f,0x92,0x9d,0x38,0xf5,0xbc,0xb6,0xda,0x21,0x10,0xff,0xf3,0xd2,
    0xcd,0x0c,0x13,0xec,0x5f,0x97,0x44,0x17,0xc4,0xa7,0x7e,0x3d,0x64,0x5d,0x19,0x73,
    0x60,0x81,0x4f,0xdc,0x22,0x2a,0x90,0x88,0x46,0xee,0xb8,0x14,0xde,0x5e,0x0b,0xdb,
    0xe0,0x32,0x3a,0x0a,0x49,0x06,0x24,0x5c,0xc2,0xd3,0xac,0x62,0x91,0x95,0xe4,0x79,
    0xe7,0xc8,0x37,0x6d,0x8d,0xd5,0x4e,0xa9,0x6c,0x56,0xf4,0xea,0x65,0x7a,0xae,0x08,
    0xba,0x78,0x25,0x2e,0x1c,0xa6,0xb4,0xc6,0xe8,0xdd,0x74,0x1f,0x4b,0xbd,0x8b,0x8a,
    0x70,0x3e,0xb5,0x66,0x48,0x03,0xf6,0x0e,0x61,0x35,0x57,0xb9,0x86,0xc1,0x1d,0x9e,
    0xe1,0xf8,0x98,0x11,0x69,0xd9,0x8e,0x94,0x9b,0x1e,0x87,0xe9,0xce,0x55,0x28,0xdf,
    0x8c,0xa1,0x89,0x0d,0xbf,0xe6,0x42,0x68,0x41,0x99,0x2d,0x0f,0xb0,0x54,0xbb,0x16,
];

const RCON: [u8; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];

#[inline]
fn xtime(x: u8) -> u8 {
    (x << 1) ^ if (x & 0x80) != 0 { 0x1b } else { 0 }
}

/// Stateful AES-128/CFB-8 cipher (IV = shared secret key, as specified by Minecraft).
#[derive(Clone)]
pub struct Aes128Cfb8 {
    round_keys: [[u8; 16]; 11],
    iv: [u8; 16],
}

impl Aes128Cfb8 {
    pub fn new(key: [u8; 16]) -> Self {
        let mut round_keys = [[0u8; 16]; 11];
        round_keys[0] = key;
        for r in 1..=10 {
            let prev = round_keys[r - 1];
            let mut next = [0u8; 16];
            // RotWord + SubWord + Rcon on last column
            next[0] = prev[0] ^ SBOX[prev[13] as usize] ^ RCON[r - 1];
            next[1] = prev[1] ^ SBOX[prev[14] as usize];
            next[2] = prev[2] ^ SBOX[prev[15] as usize];
            next[3] = prev[3] ^ SBOX[prev[12] as usize];
            for i in 4..16 {
                next[i] = prev[i] ^ next[i - 4];
            }
            round_keys[r] = next;
        }
        Self {
            round_keys,
            iv: key,
        }
    }

    fn encrypt_block(&self, input: [u8; 16]) -> [u8; 16] {
        let mut s = input;
        for i in 0..16 {
            s[i] ^= self.round_keys[0][i];
        }
        for (r, rk) in self.round_keys.iter().enumerate().skip(1) {
            // SubBytes
            for b in &mut s {
                *b = SBOX[*b as usize];
            }
            // ShiftRows
            let t = s;
            s[1] = t[5];
            s[5] = t[9];
            s[9] = t[13];
            s[13] = t[1];
            s[2] = t[10];
            s[6] = t[14];
            s[10] = t[2];
            s[14] = t[6];
            s[3] = t[15];
            s[7] = t[3];
            s[11] = t[7];
            s[15] = t[11];
            // MixColumns (rounds 1..=9)
            if r < 10 {
                for col in 0..4 {
                    let i = col * 4;
                    let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
                    let tmp = a0 ^ a1 ^ a2 ^ a3;
                    s[i] = a0 ^ tmp ^ xtime(a0 ^ a1);
                    s[i + 1] = a1 ^ tmp ^ xtime(a1 ^ a2);
                    s[i + 2] = a2 ^ tmp ^ xtime(a2 ^ a3);
                    s[i + 3] = a3 ^ tmp ^ xtime(a3 ^ a0);
                }
            }
            // AddRoundKey
            for i in 0..16 {
                s[i] ^= rk[i];
            }
        }
        s
    }

    pub fn encrypt_in_place(&mut self, data: &mut [u8]) {
        for byte in data.iter_mut() {
            let mask = self.encrypt_block(self.iv)[0];
            let cipher_byte = *byte ^ mask;
            self.iv.copy_within(1..16, 0);
            self.iv[15] = cipher_byte;
            *byte = cipher_byte;
        }
    }

    pub fn decrypt_in_place(&mut self, data: &mut [u8]) {
        for byte in data.iter_mut() {
            let cipher_byte = *byte;
            let mask = self.encrypt_block(self.iv)[0];
            self.iv.copy_within(1..16, 0);
            self.iv[15] = cipher_byte;
            *byte = cipher_byte ^ mask;
        }
    }
}

// ============================================================================
// 2. FIPS-180-4 SHA-1 + Mojang Signed Hex Digest
// ============================================================================

pub fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

/// Mojang's non-standard signed two's-complement SHA-1 hex digest used for
/// `sessionserver.mojang.com/session/minecraft/join`.
pub fn mojang_hex_digest(mut hash: [u8; 20]) -> String {
    let negative = (hash[0] & 0x80) != 0;
    if negative {
        // Two's complement negation of 160-bit big-endian integer
        let mut carry = true;
        for b in hash.iter_mut().rev() {
            let inv = !*b;
            let (val, c) = inv.overflowing_add(u8::from(carry));
            *b = val;
            carry = c;
        }
    }
    let mut hex = String::with_capacity(41);
    for b in hash {
        hex.push_str(&format!("{b:02x}"));
    }
    let trimmed = hex.trim_start_matches('0');
    let body = if trimmed.is_empty() { "0" } else { trimmed };
    if negative {
        format!("-{body}")
    } else {
        body.to_owned()
    }
}

/// Compute the Minecraft Online-Mode server hash from `(server_id, shared_secret, public_key_der)`.
pub fn mojang_server_hash(
    server_id: &str,
    shared_secret: &[u8; 16],
    public_key_der: &[u8],
) -> String {
    let mut buf = Vec::with_capacity(server_id.len() + 16 + public_key_der.len());
    buf.extend_from_slice(server_id.as_bytes());
    buf.extend_from_slice(shared_secret);
    buf.extend_from_slice(public_key_der);
    mojang_hex_digest(sha1_digest(&buf))
}

// ============================================================================
// 3. X.509 SPKI DER Parser + BigUint RSA PKCS#1 v1.5 Encryption
// ============================================================================

fn read_der_tlv<'a>(
    buf: &'a [u8],
    c: &mut usize,
    expected_tag: u8,
) -> Result<&'a [u8], ProtoError> {
    if *c >= buf.len() || buf[*c] != expected_tag {
        return Err(ProtoError::Io(format!(
            "DER expected tag 0x{expected_tag:02x}"
        )));
    }
    *c += 1;
    if *c >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let first = buf[*c];
    *c += 1;
    let len = if (first & 0x80) == 0 {
        first as usize
    } else {
        let nbytes = (first & 0x7F) as usize;
        if nbytes == 0 || nbytes > 4 || *c + nbytes > buf.len() {
            return Err(ProtoError::Io("invalid DER length".to_owned()));
        }
        let mut v = 0usize;
        for _ in 0..nbytes {
            v = (v << 8) | (buf[*c] as usize);
            *c += 1;
        }
        v
    };
    let end = c
        .checked_add(len)
        .filter(|&e| e <= buf.len())
        .ok_or(ProtoError::UnexpectedEof)?;
    let val = &buf[*c..end];
    *c = end;
    Ok(val)
}

/// Extract big-endian `(modulus_n, exponent_e)` from an X.509 SubjectPublicKeyInfo DER buffer.
pub fn parse_spki_rsa_public_key(spki_der: &[u8]) -> Result<(Vec<u8>, Vec<u8>), ProtoError> {
    let mut c = 0;
    let outer = read_der_tlv(spki_der, &mut c, 0x30)?; // SEQUENCE
    let mut oc = 0;
    let _alg_id = read_der_tlv(outer, &mut oc, 0x30)?; // AlgorithmIdentifier
    let bit_str = read_der_tlv(outer, &mut oc, 0x03)?; // BIT STRING
    if bit_str.is_empty() || bit_str[0] != 0 {
        return Err(ProtoError::Io("invalid SPKI BIT STRING".to_owned()));
    }
    let pkcs1 = &bit_str[1..];
    let mut pc = 0;
    let rsa_seq = read_der_tlv(pkcs1, &mut pc, 0x30)?;
    let mut rc = 0;
    let n = read_der_tlv(rsa_seq, &mut rc, 0x02)?;
    let e = read_der_tlv(rsa_seq, &mut rc, 0x02)?;
    let strip = |b: &[u8]| {
        let trimmed = b
            .iter()
            .position(|&x| x != 0)
            .map_or(&b[b.len()..], |i| &b[i..]);
        if trimmed.is_empty() {
            vec![0]
        } else {
            trimmed.to_vec()
        }
    };
    Ok((strip(n), strip(e)))
}

/// Little-endian 32-bit limb big unsigned integer for exact RSA modular exponentiation.
#[derive(Clone, Debug)]
struct BigUint {
    limbs: Vec<u32>,
}

impl BigUint {
    fn from_be_bytes(bytes: &[u8]) -> Self {
        let mut limbs = Vec::with_capacity(bytes.len().div_ceil(4));
        let mut i = bytes.len();
        while i > 0 {
            let start = i.saturating_sub(4);
            let mut v = 0u32;
            for &b in &bytes[start..i] {
                v = (v << 8) | (b as u32);
            }
            limbs.push(v);
            i = start;
        }
        let mut out = Self { limbs };
        out.trim();
        out
    }

    fn to_be_bytes_padded(&self, len: usize) -> Vec<u8> {
        let mut out = vec![0u8; len];
        for (idx, &limb) in self.limbs.iter().enumerate() {
            let be = limb.to_be_bytes();
            for (j, &byte) in be.iter().enumerate() {
                let pos_from_end = idx * 4 + (3 - j);
                if pos_from_end < len {
                    out[len - 1 - pos_from_end] = byte;
                }
            }
        }
        out
    }

    fn trim(&mut self) {
        while self.limbs.len() > 1 && self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
        if self.limbs.is_empty() {
            self.limbs.push(0);
        }
    }

    fn bit_len(&self) -> usize {
        let top = *self.limbs.last().unwrap_or(&0);
        if top == 0 {
            0
        } else {
            (self.limbs.len() - 1) * 32 + (32 - top.leading_zeros() as usize)
        }
    }

    fn get_bit(&self, bit: usize) -> bool {
        let limb = bit / 32;
        if limb >= self.limbs.len() {
            return false;
        }
        ((self.limbs[limb] >> (bit % 32)) & 1) != 0
    }

    fn cmp_val(&self, other: &Self) -> std::cmp::Ordering {
        if self.limbs.len() != other.limbs.len() {
            return self.limbs.len().cmp(&other.limbs.len());
        }
        for i in (0..self.limbs.len()).rev() {
            if self.limbs[i] != other.limbs[i] {
                return self.limbs[i].cmp(&other.limbs[i]);
            }
        }
        std::cmp::Ordering::Equal
    }

    fn sub_in_place(&mut self, other: &Self) {
        let mut borrow = 0i64;
        for i in 0..self.limbs.len() {
            let a = self.limbs[i] as i64;
            let b = other.limbs.get(i).copied().unwrap_or(0) as i64;
            let mut diff = a - b - borrow;
            if diff < 0 {
                diff += 1i64 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            self.limbs[i] = diff as u32;
        }
        self.trim();
    }

    fn shl1_add_bit(&mut self, bit: bool) {
        let mut carry = u32::from(bit);
        for l in &mut self.limbs {
            let next_carry = *l >> 31;
            *l = (*l << 1) | carry;
            carry = next_carry;
        }
        if carry != 0 {
            self.limbs.push(carry);
        }
    }

    fn mul(&self, other: &Self) -> Self {
        let mut out = vec![0u32; self.limbs.len() + other.limbs.len()];
        for (i, &a) in self.limbs.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in other.limbs.iter().enumerate() {
                let prod = (a as u64) * (b as u64) + (out[i + j] as u64) + carry;
                out[i + j] = prod as u32;
                carry = prod >> 32;
            }
            if carry != 0 {
                out[i + other.limbs.len()] = out[i + other.limbs.len()].wrapping_add(carry as u32);
            }
        }
        let mut r = Self { limbs: out };
        r.trim();
        r
    }

    fn rem(&self, modulus: &Self) -> Self {
        let mut r = Self { limbs: vec![0] };
        for bit in (0..self.bit_len()).rev() {
            r.shl1_add_bit(self.get_bit(bit));
            if r.cmp_val(modulus) != std::cmp::Ordering::Less {
                r.sub_in_place(modulus);
            }
        }
        r
    }

    fn modpow(&self, exp: &Self, modulus: &Self) -> Self {
        let mut result = Self { limbs: vec![1] };
        let mut base = self.rem(modulus);
        for bit in 0..exp.bit_len() {
            if exp.get_bit(bit) {
                result = result.mul(&base).rem(modulus);
            }
            base = base.mul(&base).rem(modulus);
        }
        result
    }
}

/// Fill `buf` with cryptographically secure random bytes from the OS CSPRNG.
pub fn fill_os_random(buf: &mut [u8]) -> Result<(), ProtoError> {
    #[cfg(unix)]
    {
        use std::io::Read;
        let mut f = std::fs::File::open("/dev/urandom")
            .map_err(|e| ProtoError::Io(format!("failed to open /dev/urandom: {e}")))?;
        f.read_exact(buf)
            .map_err(|e| ProtoError::Io(format!("failed to read /dev/urandom: {e}")))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        use rand::RngCore;
        rand::rngs::OsRng
            .try_fill_bytes(buf)
            .map_err(|e| ProtoError::Io(format!("OS CSPRNG failed: {e}")))
    }
}

/// Generate a 16-byte shared secret from the OS CSPRNG.
pub fn generate_shared_secret() -> Result<[u8; 16], ProtoError> {
    let mut out = [0u8; 16];
    fill_os_random(&mut out)?;
    Ok(out)
}

/// Encrypt `plaintext` using RSA PKCS#1 v1.5 (Type 2 padding) with an X.509 SPKI DER public key.
pub fn rsa_pkcs1_v15_encrypt(spki_der: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, ProtoError> {
    let (n_bytes, e_bytes) = parse_spki_rsa_public_key(spki_der)?;
    let k = n_bytes.len();
    if plaintext.len() + 11 > k {
        return Err(ProtoError::Io(
            "RSA plaintext too long for key modulus".to_owned(),
        ));
    }
    let ps_len = k - plaintext.len() - 3;
    let mut em = Vec::with_capacity(k);
    em.push(0x00);
    em.push(0x02);
    // RFC 8017 §7.2.1: PS must consist of independently random non-zero octets.
    let mut rnd = [0u8; 64];
    let mut need = ps_len;
    while need > 0 {
        fill_os_random(&mut rnd)?;
        for &b in &rnd {
            if b != 0 {
                em.push(b);
                need -= 1;
                if need == 0 {
                    break;
                }
            }
        }
    }
    em.push(0x00);
    em.extend_from_slice(plaintext);

    let m = BigUint::from_be_bytes(&em);
    let n = BigUint::from_be_bytes(&n_bytes);
    let e = BigUint::from_be_bytes(&e_bytes);
    let c = m.modpow(&e, &n);
    Ok(c.to_be_bytes_padded(k))
}

// ─── N26 (v195): Pure-Rust SHA-256 + RSA PKCS#1 v1.5 sha256WithRSAEncryption ─────────────────────

/// Pure-Rust FIPS 180-4 SHA-256 digest (zero C dependencies).
pub fn sha256_digest(input: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(input.len() + 72);
    msg.extend_from_slice(input);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in msg.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Decode a PEM-encoded block (`-----BEGIN ...-----` / `-----END ...-----`) into raw DER bytes.
pub fn parse_pem_der(pem: &str) -> Result<Vec<u8>, ProtoError> {
    let mut b64 = String::with_capacity(pem.len());
    for line in pem.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("-----") {
            continue;
        }
        b64.push_str(trimmed);
    }
    crate::mojang_auth::base64_decode(&b64)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| ProtoError::Io("invalid PEM base64 payload".to_owned()))
}

/// Parsed RSA private key `(n, d)` for pure-Rust PKCS#1 v1.5 signing.
#[derive(Clone, Debug)]
pub struct RsaPrivateKey {
    n: BigUint,
    d: BigUint,
    modulus_bytes: usize,
}

impl RsaPrivateKey {
    pub fn modulus_bytes(&self) -> usize {
        self.modulus_bytes
    }
}

/// Parse an RSA private key from PEM (supports both PKCS#8 `BEGIN PRIVATE KEY` and PKCS#1 `BEGIN RSA PRIVATE KEY`).
pub fn parse_rsa_private_key_pem(pem: &str) -> Result<RsaPrivateKey, ProtoError> {
    let der = parse_pem_der(pem)?;
    let mut c0 = 0usize;
    let seq = read_der_tlv(&der, &mut c0, 0x30)?;
    let mut off = 0usize;
    let _ver = read_der_tlv(seq, &mut off, 0x02)?;
    let next_tag = seq.get(off).copied().ok_or(ProtoError::UnexpectedEof)?;
    let pkcs1_seq = if next_tag == 0x30 {
        // PKCS#8 PrivateKeyInfo: version, AlgorithmIdentifier (SEQUENCE), privateKey (OCTET STRING)
        let _alg = read_der_tlv(seq, &mut off, 0x30)?;
        let oct_val = read_der_tlv(seq, &mut off, 0x04)?;
        let mut inner_c = 0usize;
        read_der_tlv(oct_val, &mut inner_c, 0x30)?
    } else if next_tag == 0x02 {
        // Raw PKCS#1 RSAPrivateKey: version, n, e, d, ...
        seq
    } else {
        return Err(ProtoError::Io(
            "unrecognized RSA private key DER structure".to_owned(),
        ));
    };

    // Parse PKCS#1 RSAPrivateKey: version (0x02), n (0x02), e (0x02), d (0x02)
    let mut p = 0usize;
    let _v = read_der_tlv(pkcs1_seq, &mut p, 0x02)?;
    let n_raw = read_der_tlv(pkcs1_seq, &mut p, 0x02)?;
    let _e_raw = read_der_tlv(pkcs1_seq, &mut p, 0x02)?;
    let d_raw = read_der_tlv(pkcs1_seq, &mut p, 0x02)?;

    fn strip_zeros(b: &[u8]) -> &[u8] {
        b.iter().position(|&x| x != 0).map_or(&b[..0], |i| &b[i..])
    }
    let n_bytes = strip_zeros(n_raw);
    let d_bytes = strip_zeros(d_raw);
    if n_bytes.len() < 64 || d_bytes.is_empty() {
        return Err(ProtoError::Io(
            "RSA private key modulus too small".to_owned(),
        ));
    }
    Ok(RsaPrivateKey {
        n: BigUint::from_be_bytes(n_bytes),
        d: BigUint::from_be_bytes(d_bytes),
        modulus_bytes: n_bytes.len(),
    })
}

/// Pure-Rust RSA PKCS#1 v1.5 `sha256WithRSAEncryption` signature (256 bytes for RSA-2048).
pub fn rsa_pkcs1_v15_sha256_sign(
    priv_key: &RsaPrivateKey,
    message: &[u8],
) -> Result<Vec<u8>, ProtoError> {
    // DER DigestInfo prefix for SHA-256 (OID 2.16.840.1.101.3.4.2.1, NULL params, 32-byte OCTET STRING)
    const SHA256_DIGEST_INFO_PREFIX: [u8; 19] = [
        0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01,
        0x05, 0x00, 0x04, 0x20,
    ];
    let digest = sha256_digest(message);
    let t_len = SHA256_DIGEST_INFO_PREFIX.len() + digest.len();
    let k = priv_key.modulus_bytes;
    if k < t_len + 11 {
        return Err(ProtoError::Io(
            "RSA modulus too short for PKCS#1 v1.5 SHA-256".to_owned(),
        ));
    }
    let ps_len = k - t_len - 3;
    let mut em = Vec::with_capacity(k);
    em.push(0x00);
    em.push(0x01);
    em.resize(2 + ps_len, 0xFF);
    em.push(0x00);
    em.extend_from_slice(&SHA256_DIGEST_INFO_PREFIX);
    em.extend_from_slice(&digest);

    let m = BigUint::from_be_bytes(&em);
    let sig = m.modpow(&priv_key.d, &priv_key.n);
    Ok(sig.to_be_bytes_padded(k))
}

/// Build the canonical Minecraft Java 1.19.3+ / 26.4.1 signed chat payload:
/// `(1i32, sender_uuid, session_id, msg_index, salt, timestamp_secs, msg_len, msg_bytes, last_seen_count, last_seen...)`.
#[allow(clippy::too_many_arguments)]
pub fn build_chat_sign_payload(
    sender_uuid: &[u8; 16],
    session_id: &[u8; 16],
    message_index: i32,
    salt: i64,
    timestamp_secs: i64,
    message: &str,
    last_seen_signatures: &[[u8; 256]],
) -> Vec<u8> {
    let mut sign_input = Vec::with_capacity(64 + message.len() + last_seen_signatures.len() * 256);
    sign_input.extend_from_slice(&1i32.to_be_bytes());
    sign_input.extend_from_slice(sender_uuid);
    sign_input.extend_from_slice(session_id);
    sign_input.extend_from_slice(&message_index.to_be_bytes());
    sign_input.extend_from_slice(&salt.to_be_bytes());
    sign_input.extend_from_slice(&timestamp_secs.to_be_bytes());
    sign_input.extend_from_slice(&(message.len() as i32).to_be_bytes());
    sign_input.extend_from_slice(message.as_bytes());
    sign_input.extend_from_slice(&(last_seen_signatures.len() as i32).to_be_bytes());
    for prev_sig in last_seen_signatures {
        sign_input.extend_from_slice(prev_sig);
    }
    sign_input
}

/// Sign a Minecraft Java 26.4.1 chat message with RSA-2048 PKCS#1 v1.5 SHA-256, returning the 256-byte signature.
#[allow(clippy::too_many_arguments)]
pub fn sign_chat_message_payload(
    priv_key: &RsaPrivateKey,
    sender_uuid: &[u8; 16],
    session_id: &[u8; 16],
    message_index: i32,
    salt: i64,
    timestamp_secs: i64,
    message: &str,
    last_seen_signatures: &[[u8; 256]],
) -> Result<[u8; 256], ProtoError> {
    let payload = build_chat_sign_payload(
        sender_uuid,
        session_id,
        message_index,
        salt,
        timestamp_secs,
        message,
        last_seen_signatures,
    );
    let sig = rsa_pkcs1_v15_sha256_sign(priv_key, &payload)?;
    if sig.len() != 256 {
        return Err(ProtoError::Io(format!(
            "expected 256-byte RSA-2048 chat signature, got {} bytes",
            sig.len()
        )));
    }
    let mut fixed = [0u8; 256];
    fixed.copy_from_slice(&sig);
    Ok(fixed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mojang_sha1_official_wiki_vectors() {
        assert_eq!(
            mojang_hex_digest(sha1_digest(b"Notch")),
            "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48"
        );
        assert_eq!(
            mojang_hex_digest(sha1_digest(b"jeb_")),
            "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1"
        );
        assert_eq!(
            mojang_hex_digest(sha1_digest(b"simon")),
            "88e16a1019277b15d58faf0541e11910eb756f6"
        );
    }

    #[test]
    fn aes128_cfb8_encrypt_decrypt_roundtrip() {
        let key = [
            0x2b, 0x7e, 0x15, 0x16, 0x28, 0xae, 0xd2, 0xa6, 0xab, 0xf7, 0x15, 0x88, 0x09, 0xcf,
            0x4f, 0x3c,
        ];
        let mut enc = Aes128Cfb8::new(key);
        let mut dec = Aes128Cfb8::new(key);
        let original = b"RustCraft 26.4.1 Online-Mode AES-128/CFB8 Packet Stream!".to_vec();
        let mut buf = original.clone();
        enc.encrypt_in_place(&mut buf);
        assert_ne!(buf, original);
        dec.decrypt_in_place(&mut buf);
        assert_eq!(buf, original);
    }

    #[test]
    fn rsa_pkcs1_v15_sha256_sign_and_verify_self_consistency() {
        // NIST SHA-256 vector for "abc"
        let abc = sha256_digest(b"abc");
        let abc_hex: String = abc.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            abc_hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let n_bytes: [u8; 64] = [
            0x89, 0x8f, 0xfc, 0x60, 0x2b, 0xae, 0x94, 0x14, 0x0d, 0x22, 0xcd, 0x56, 0xd5, 0xff,
            0x9b, 0xc6, 0x0b, 0x77, 0xff, 0x10, 0x59, 0x05, 0x24, 0xb0, 0x83, 0xa5, 0xf4, 0x2e,
            0x1a, 0xdf, 0x62, 0xd7, 0x16, 0x3c, 0xee, 0x96, 0x06, 0xc8, 0x0f, 0xd1, 0x10, 0x64,
            0x99, 0x27, 0x34, 0x38, 0x2b, 0x44, 0xe8, 0x43, 0xaa, 0x1c, 0x6f, 0x97, 0x38, 0x57,
            0x9a, 0xf2, 0x50, 0x02, 0xb6, 0x37, 0x9b, 0x53,
        ];
        let d_bytes: [u8; 64] = [
            0x24, 0x33, 0x97, 0x48, 0x3b, 0xd6, 0xaa, 0xb3, 0x88, 0x2d, 0x73, 0x7a, 0x79, 0xc0,
            0xd5, 0xde, 0xcd, 0x9f, 0xdb, 0xa9, 0x12, 0xb4, 0x4e, 0xce, 0x81, 0x26, 0xc8, 0x56,
            0xe5, 0xcd, 0x89, 0xf6, 0x0b, 0xe7, 0x3f, 0x22, 0x95, 0x4c, 0xd0, 0x3e, 0x93, 0xc8,
            0xff, 0x64, 0x6a, 0x09, 0x13, 0x69, 0x5e, 0xac, 0x3c, 0xeb, 0x15, 0x20, 0x1c, 0x9b,
            0x46, 0x78, 0x28, 0x07, 0x42, 0x1b, 0xb1, 0xf1,
        ];
        let e_bytes: [u8; 3] = [0x01, 0x00, 0x01];

        let priv_key = RsaPrivateKey {
            n: BigUint::from_be_bytes(&n_bytes),
            d: BigUint::from_be_bytes(&d_bytes),
            modulus_bytes: n_bytes.len(),
        };
        let msg = b"RustCraft N30 protocol 779 chained chat signature vector";
        let sig = rsa_pkcs1_v15_sha256_sign(&priv_key, msg).expect("sign must succeed");
        assert_eq!(sig.len(), 64);

        // Pure-Rust public verification: sig^e mod n must recover exact PKCS#1 v1.5 DigestInfo + SHA-256(msg)
        let recovered = BigUint::from_be_bytes(&sig)
            .modpow(
                &BigUint::from_be_bytes(&e_bytes),
                &BigUint::from_be_bytes(&n_bytes),
            )
            .to_be_bytes_padded(64);
        assert_eq!(recovered[0], 0x00);
        assert_eq!(recovered[1], 0x01);
        let digest_info_prefix: [u8; 19] = [
            0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02,
            0x01, 0x05, 0x00, 0x04, 0x20,
        ];
        let sep = 64 - 19 - 32 - 1;
        assert!(recovered[2..sep].iter().all(|&b| b == 0xFF));
        assert_eq!(recovered[sep], 0x00);
        assert_eq!(&recovered[sep + 1..sep + 20], &digest_info_prefix);
        assert_eq!(&recovered[sep + 20..], &sha256_digest(msg));

        // Mutated message must not match recovered digest
        let tampered = sha256_digest(b"RustCraft N30 protocol 779 tampered chat vector");
        assert_ne!(&recovered[sep + 20..], &tampered);
    }

    #[test]
    fn chat_signing_produces_256_byte_rsa2048_signature_and_tracks_index() {
        // Synthetic 2048-bit (256-byte) RSA modulus & exponent to verify 256-byte signature output
        // and canonical payload sensitivity to message_index and last_seen_signatures.
        let mut n_bytes = [0xA5u8; 256];
        n_bytes[0] = 0xC1;
        n_bytes[255] = 0x01;
        let d_bytes = [0x01u8, 0x00, 0x01];
        let priv_key = RsaPrivateKey {
            n: BigUint::from_be_bytes(&n_bytes),
            d: BigUint::from_be_bytes(&d_bytes),
            modulus_bytes: 256,
        };
        let sender = [0x11u8; 16];
        let session = [0x22u8; 16];

        let mut msg_index = 0i32;
        let mut last_seen: Vec<[u8; 256]> = Vec::new();

        let sig0 = sign_chat_message_payload(
            &priv_key,
            &sender,
            &session,
            msg_index,
            12345,
            1_700_000_000,
            "hello 26.4.1",
            &last_seen,
        )
        .expect("RSA-2048 chat sign #0");
        assert_eq!(sig0.len(), 256);
        msg_index += 1;
        last_seen.push(sig0);

        let sig1 = sign_chat_message_payload(
            &priv_key,
            &sender,
            &session,
            msg_index,
            12345,
            1_700_000_000,
            "hello 26.4.1",
            &last_seen,
        )
        .expect("RSA-2048 chat sign #1");
        assert_eq!(sig1.len(), 256);
        assert_ne!(
            sig0, sig1,
            "incremented index and last_seen chain must alter signature"
        );
        msg_index += 1;
        assert_eq!(msg_index, 2);
    }
}
