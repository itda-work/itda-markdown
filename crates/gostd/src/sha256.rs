//! SHA-256(FIPS 180-4). 문법·테마·원문의 지문에만 쓴다.

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
    0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
    0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
    0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
    0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// 이어 재는 해시.
pub struct Sha256 {
    state: [u32; 8],
    block: Vec<u8>,
    len: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        let state = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
        Self { state, block: Vec::with_capacity(64), len: 0 }
    }
}

impl Sha256 {
    pub fn write(&mut self, mut b: &[u8]) {
        self.len += b.len() as u64;
        if !self.block.is_empty() {
            let n = b.len().min(64 - self.block.len());
            self.block.extend_from_slice(&b[..n]);
            b = &b[n..];
            if self.block.len() < 64 {
                return;
            }
            let full = std::mem::take(&mut self.block);
            self.compress(&full);
        }
        let (blocks, rest) = b.as_chunks::<64>();
        blocks.iter().for_each(|c| self.compress(c));
        self.block.extend_from_slice(rest);
    }

    fn compress(&mut self, block: &[u8]) {
        let mut w = [0u32; 64];
        for (w, b) in w.iter_mut().zip(block.as_chunks::<4>().0) {
            *w = u32::from_be_bytes(*b);
        }
        for i in 16..64 {
            let (a, b) = (w[i - 15], w[i - 2]);
            let s0 = a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3);
            let s1 = b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for (k, w) in K.iter().zip(w) {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let t1 = h.wrapping_add(s1).wrapping_add((e & f) ^ (!e & g)).wrapping_add(*k).wrapping_add(w);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let t2 = s0.wrapping_add((a & b) ^ (a & c) ^ (b & c));
            (h, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(t1), c, b, a, t1.wrapping_add(t2));
        }
        for (s, v) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *s = s.wrapping_add(v);
        }
    }

    /// 소문자 16진 64 자리.
    pub fn hex(mut self) -> String {
        let bits = self.len.wrapping_mul(8);
        let mut tail = vec![0x80];
        tail.resize(1 + (119 - self.block.len()) % 64, 0);
        tail.extend_from_slice(&bits.to_be_bytes());
        self.write(&tail);
        self.state.iter().map(|w| format!("{w:08x}")).collect()
    }
}

/// `b` 의 해시(소문자 16진).
pub fn hex(b: &[u8]) -> String {
    let mut h = Sha256::default();
    h.write(b);
    h.hex()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values() {
        assert_eq!(hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(&[b'a'; 1_000_000]), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }

    /// 나눠 써도 같다 — 덩이 경계의 앞뒤 길이마다.
    #[test]
    fn split_writes() {
        let b: Vec<u8> = (0..200u8).collect();
        for n in 0..b.len() {
            for at in [0, 1, 55, 56, 63, 64, 65, 128].into_iter().filter(|&at| at <= n) {
                let mut h = Sha256::default();
                h.write(&b[..at]);
                h.write(&b[at..n]);
                assert_eq!(h.hex(), hex(&b[..n]), "{n} {at}");
            }
        }
    }
}
