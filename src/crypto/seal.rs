use super::blake3::hash_parts;
use super::chacha;
use super::rng;
use super::{Point, Scalar};
use crate::bail;
use crate::util::Result;

fn keys(shared: &Point, eph: &[u8; 32], recipient: &[u8; 32]) -> ([u8; 32], [u8; 32]) {
    let s = shared.compress();
    (
        hash_parts("ehiko 2026 seal request key", &[&s, eph, recipient]),
        hash_parts("ehiko 2026 seal response key", &[&s, eph, recipient]),
    )
}

pub fn seal(recipient: &Point, aad: &[u8], pt: &[u8]) -> Vec<u8> {
    seal_with_response_key(recipient, aad, pt).0
}

pub fn seal_with_response_key(recipient: &Point, aad: &[u8], pt: &[u8]) -> (Vec<u8>, [u8; 32]) {
    let e = Scalar::random();
    let eph = Point::mul_base(&e).compress();
    let rc = recipient.compress();
    let (k, rk) = keys(&recipient.mul(&e), &eph, &rc);
    let nonce = rng::bytes24();
    let mut out = Vec::with_capacity(56 + pt.len() + 16);
    out.extend_from_slice(&eph);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&chacha::seal(&k, &nonce, aad, pt));
    (out, rk)
}

pub fn open(secret: &Scalar, aad: &[u8], data: &[u8]) -> Result<(Vec<u8>, [u8; 32])> {
    if data.len() < 56 + 16 {
        bail!("sealed message too short");
    }
    let eph: [u8; 32] = data[..32].try_into().unwrap();
    let nonce: [u8; 24] = data[32..56].try_into().unwrap();
    let e = Point::decode_checked(&eph)?;
    let rc = Point::mul_base(secret).compress();
    let (k, rk) = keys(&e.mul(secret), &eph, &rc);
    Ok((chacha::open(&k, &nonce, aad, &data[56..])?, rk))
}

pub const HYBRID_MAGIC: &[u8; 4] = b"EHQ1";

fn hybrid_key(shared: &Point, eph: &[u8; 32], recipient: &[u8; 32], kem_key: &[u8; 32], kem_ct: &[u8]) -> [u8; 32] {
    hash_parts("ehiko 2026 hybrid seal key", &[&shared.compress(), eph, recipient, kem_key, kem_ct])
}

pub fn seal_hybrid(recipient: &Point, ek: &[u8], aad: &[u8], pt: &[u8]) -> Result<Vec<u8>> {
    let (kem_key, kem_ct) = super::mlkem::encaps(ek)?;
    let e = Scalar::random();
    let eph = Point::mul_base(&e).compress();
    let k = hybrid_key(&recipient.mul(&e), &eph, &recipient.compress(), &kem_key, &kem_ct);
    let nonce = rng::bytes24();
    let mut out = Vec::with_capacity(4 + kem_ct.len() + 56 + pt.len() + 16);
    out.extend_from_slice(HYBRID_MAGIC);
    out.extend_from_slice(&kem_ct);
    out.extend_from_slice(&eph);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&chacha::seal(&k, &nonce, aad, pt));
    Ok(out)
}

pub fn is_hybrid(data: &[u8]) -> bool {
    data.starts_with(HYBRID_MAGIC)
}

pub fn open_hybrid(secret: &Scalar, dk: &[u8], aad: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    let ct_len = super::mlkem::CT_LEN;
    if !is_hybrid(data) || data.len() < 4 + ct_len + 56 + 16 {
        bail!("not a hybrid sealed message");
    }
    let kem_ct = &data[4..4 + ct_len];
    let rest = &data[4 + ct_len..];
    let eph: [u8; 32] = rest[..32].try_into().unwrap();
    let nonce: [u8; 24] = rest[32..56].try_into().unwrap();
    let e = Point::decode_checked(&eph)?;
    let kem_key = super::mlkem::decaps(dk, kem_ct)?;
    let k = hybrid_key(&e.mul(secret), &eph, &Point::mul_base(secret).compress(), &kem_key, kem_ct);
    chacha::open(&k, &nonce, aad, &rest[56..])
}

pub fn seal_best(recipient: &Point, ek: &[u8], aad: &[u8], pt: &[u8]) -> Vec<u8> {
    if ek.len() == super::mlkem::EK_LEN {
        if let Ok(v) = seal_hybrid(recipient, ek, aad, pt) {
            return v;
        }
    }
    seal(recipient, aad, pt)
}

pub fn open_any(secret: &Scalar, dk: &[u8], aad: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    if is_hybrid(data) {
        open_hybrid(secret, dk, aad, data)
    } else {
        Ok(open(secret, aad, data)?.0)
    }
}

pub fn sym_seal(key: &[u8; 32], aad: &[u8], pt: &[u8]) -> Vec<u8> {
    let nonce = rng::bytes24();
    let mut out = nonce.to_vec();
    out.extend_from_slice(&chacha::seal(key, &nonce, aad, pt));
    out
}

pub fn sym_open(key: &[u8; 32], aad: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 24 + 16 {
        bail!("ciphertext too short");
    }
    chacha::open(key, data[..24].try_into().unwrap(), aad, &data[24..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_wrong_key() {
        let sk = Scalar::random();
        let pk = Point::mul_base(&sk);
        let (ct, rk) = seal_with_response_key(&pk, b"aad", b"secret");
        let (pt, rk2) = open(&sk, b"aad", &ct).unwrap();
        assert_eq!(pt, b"secret");
        assert_eq!(rk, rk2);
        assert!(open(&Scalar::random(), b"aad", &ct).is_err());
        assert!(open(&sk, b"other", &ct).is_err());
        let s = sym_seal(&[9; 32], b"a", b"hi");
        let (ek, dk) = super::super::mlkem::keygen_from_seed(&[7; 64]);
        let h = seal_hybrid(&pk, &ek, b"aad", b"quantum").unwrap();
        assert!(is_hybrid(&h));
        assert_eq!(open_any(&sk, &dk, b"aad", &h).unwrap(), b"quantum");
        assert!(open_any(&Scalar::random(), &dk, b"aad", &h).is_err());
        let (_, dk2) = super::super::mlkem::keygen_from_seed(&[8; 64]);
        assert!(open_any(&sk, &dk2, b"aad", &h).is_err());
        assert_eq!(open_any(&sk, &dk, b"aad", &seal_best(&pk, &[], b"aad", b"old")).unwrap(), b"old");
        assert_eq!(sym_open(&[9; 32], b"a", &s).unwrap(), b"hi");
    }
}
