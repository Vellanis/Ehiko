use super::argon2::{argon2id, Params};
use super::blake3::hash_parts;
use super::seal::{sym_open, sym_seal};
use super::{Point, Scalar};
use crate::util::Result;

pub struct Blind {
    r: Scalar,
}

fn input_point(account: &str, password: &[u8]) -> Point {
    Point::hash("ehiko 2026 oprf input", &[account.as_bytes(), password])
}

pub fn blind(account: &str, password: &[u8]) -> (Blind, [u8; 32]) {
    let r = Scalar::random();
    let b = input_point(account, password).mul(&r);
    (Blind { r }, b.compress())
}

pub fn evaluate(key: &Scalar, blinded: &[u8; 32]) -> Result<[u8; 32]> {
    let p = Point::decode_checked(blinded)?;
    Ok(p.mul(key).compress())
}

pub fn finalize(b: &Blind, account: &str, password: &[u8], evaluated: &[u8; 32]) -> Result<[u8; 32]> {
    let z = Point::decode_checked(evaluated)?;
    let n = z.mul(&b.r.invert());
    Ok(hash_parts("ehiko 2026 oprf output", &[account.as_bytes(), password, &n.compress()]))
}

pub fn params() -> Params {
    match std::env::var("EHIKO_ARGON2_KIB").ok().and_then(|v| v.parse().ok()) {
        Some(m) => Params { t_cost: 3, m_kib: m, lanes: 1 },
        None => Params::login(),
    }
}

fn envelope_key(account: &str, rwd: &[u8; 32], p: &Params) -> [u8; 32] {
    let salt = hash_parts("ehiko 2026 envelope salt", &[account.as_bytes()]);
    let k = argon2id(rwd, &salt, b"", b"ehiko envelope", p, 32);
    k.try_into().unwrap()
}

pub fn seal_envelope(account: &str, rwd: &[u8; 32], p: &Params, secret: &[u8]) -> Vec<u8> {
    let k = envelope_key(account, rwd, p);
    sym_seal(&k, account.as_bytes(), secret)
}

pub fn open_envelope(account: &str, rwd: &[u8; 32], p: &Params, env: &[u8]) -> Result<Vec<u8>> {
    let k = envelope_key(account, rwd, p);
    sym_open(&k, account.as_bytes(), env).map_err(|_| crate::err!("wrong password"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_roundtrip() {
        let p = Params { t_cost: 1, m_kib: 64, lanes: 1 };
        let k = Scalar::random();
        let (b, req) = blind("alice", b"hunter2");
        let rwd = finalize(&b, "alice", b"hunter2", &evaluate(&k, &req).unwrap()).unwrap();
        let env = seal_envelope("alice", &rwd, &p, b"identity seed");
        let (b2, req2) = blind("alice", b"hunter2");
        assert_ne!(req, req2, "blinded requests are unlinkable");
        let rwd2 = finalize(&b2, "alice", b"hunter2", &evaluate(&k, &req2).unwrap()).unwrap();
        assert_eq!(open_envelope("alice", &rwd2, &p, &env).unwrap(), b"identity seed");
        let (b3, req3) = blind("alice", b"hunter3");
        let rwd3 = finalize(&b3, "alice", b"hunter3", &evaluate(&k, &req3).unwrap()).unwrap();
        assert!(open_envelope("alice", &rwd3, &p, &env).is_err());
        let (b4, req4) = blind("alice", b"hunter2");
        let rwd4 = finalize(&b4, "alice", b"hunter2", &evaluate(&Scalar::random(), &req4).unwrap()).unwrap();
        assert!(open_envelope("alice", &rwd4, &p, &env).is_err());
    }
}
