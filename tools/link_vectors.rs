//! Standalone T-195 test vector generator. Only public synthetic test inputs.
//! Build outside the workspace as described in T-195-interop-linux.md.
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::io::{self, Read};

const LIMIT: usize = 16_384;
const KEY: [u8; 32] = sequence(0);
const CLIENT: [u8; 32] = sequence(32);
const SERVER: [u8; 32] = sequence(64);

const fn sequence(start: u8) -> [u8; 32] {
    let mut bytes = [0; 32];
    let mut i = 0;
    while i < 32 {
        bytes[i] = start + i as u8;
        i += 1;
    }
    bytes
}

fn transcript(role: u8, bodies: &[&[u8]]) -> Hmac<Sha256> {
    let mut state = Hmac::<Sha256>::new_from_slice(&KEY).unwrap();
    state.update(b"rizzdaw.link.v2\0");
    state.update(&[role]);
    state.update(&CLIENT);
    state.update(&SERVER);
    for body in bodies {
        state.update(&u32::try_from(body.len()).unwrap().to_be_bytes());
        state.update(body);
    }
    state
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut text, byte| {
        write!(text, "{byte:02x}").unwrap();
        text
    })
}

// Read a complete synthetic H/C transcript followed by the reply body, all
// LF-terminated. No JSON interpretation, pairing file, socket or dispatch.
fn vectors(input: &str) -> Option<String> {
    let mut lines = input.strip_suffix('\n')?.split('\n');
    let hello = lines.next()?;
    let call = lines.next()?;
    let reply = lines.next()?;
    if lines.next().is_some()
        || input.contains('\r')
        || hello != format!("V2 H {}", hex(&CLIENT))
        || hello.len() + call.len() + 2 > LIMIT
    {
        return None;
    }
    let (tag, request) = call.strip_prefix("V2 C ")?.split_once(' ')?;
    if tag.len() != 64 || !tag.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut raw = [0; 32];
    for (i, byte) in raw.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&tag[2 * i..2 * i + 2], 16).ok()?;
    }
    transcript(b'C', &[request.as_bytes()])
        .verify_slice(&raw)
        .ok()?;
    let proof = transcript(b'S', &[]).finalize().into_bytes();
    let response = transcript(b'R', &[request.as_bytes(), reply.as_bytes()])
        .finalize()
        .into_bytes();
    let lines = format!(
        "V2 S {} {}\nV2 R {} {reply}\n",
        hex(&SERVER),
        hex(&proof),
        hex(&response)
    );
    (lines.len() <= LIMIT).then_some(lines)
}

fn main() {
    let mut input = String::new();
    let mut reader = io::stdin().take(2 * LIMIT as u64 + 1);
    if reader.read_to_string(&mut input).is_ok()
        && let Some(output) = vectors(&input)
    {
        print!("{output}");
    } else {
        std::process::exit(2);
    }
}
