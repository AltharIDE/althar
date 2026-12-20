//! Frames, as the pipe to the runtime carries them (apps/desktop/src/runtime/parent/channels.ts): four bytes of the
//! connection's number, four of the body's length, both big-endian, then the body, the contract's wire JSON
//! (`encodeWire`, packages/contracts/src/protocol/wire.ts). Connection 0 is the control channel; every other is a
//! window's. A window's stream in the app carries its frames as a workspace's socket does (`streamPort`): four bytes of
//! length, then the body, so the API's client (`althar-contract`) reads it as it reads any other.
//!
//! The wire's JSON says what each array and object is, `{"type":"array","value":[…]}` and `{"type":"object","value":
//! [[key, value], …]}`, so a value someone wrote can't pass for the protocol's. It is read and written as the API's own
//! client reads and writes it (`althar_contract::wire`): as deep as wire.ts lets a value be, which is deeper JSON than
//! serde_json reads by default, and with half an emoji, which `JSON.stringify` writes as a lone surrogate's escape when a
//! string was cut through one, read as the replacement character rather than refused. A window's frames pass through
//! the shell unread.

use std::io::{self, Read, Write};

use althar_contract::wire::{decode_json, encode_json};
use serde_json::Value;

/// The longest frame either end sends: the API's largest message, with room for the wire's own.
pub const MAX_FRAME: usize = 96 * 1024 * 1024;

fn invalid(what: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.into())
}

/// A message as a frame's body: `{"version":1,"data":…}`, each array and object saying what it is.
pub fn encode(message: &Value) -> io::Result<Vec<u8>> {
    encode_json(message).map_err(|error| invalid(error.to_string()))
}

/// A frame's body as the message it carries. What JSON lacks comes as JSON has it: `undefined` as null, a `bigint` as
/// its digits, `bytes` as their base64. The error says where the body went wrong, never what it holds.
pub fn decode(body: &[u8]) -> io::Result<Value> {
    decode_json(body).map_err(|error| invalid(error.to_string()))
}

/// The type a control message's body says it is, where one can be found without reading it whole: for the log, when
/// the body can't be read. encodeWire writes an object's fields as pairs, so a message's type is `["type","…"]`.
pub fn kind_in(body: &[u8]) -> Option<&str> {
    const SAYS: &[u8] = br#"["type",""#;
    let at = body.windows(SAYS.len()).position(|window| window == SAYS)? + SAYS.len();
    let rest = &body[at..];
    let end = rest.iter().position(|byte| *byte == b'"')?;
    let kind = std::str::from_utf8(&rest[..end]).ok()?;
    // Only what a type looks like: never a piece of something else that happened to follow.
    (!kind.is_empty()
        && kind.len() <= 64
        && kind
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'-'))
    .then_some(kind)
}

/// A body's length as a frame says it, where a frame may carry it.
fn length_of(body: &[u8]) -> io::Result<[u8; 4]> {
    u32::try_from(body.len())
        .ok()
        .filter(|length| *length > 0 && *length as usize <= MAX_FRAME)
        .map(u32::to_be_bytes)
        .ok_or_else(|| invalid("a body no frame can carry"))
}

/// Fills `header` from the stream: false where it ended before the first byte.
fn read_header(reader: &mut impl Read, header: &mut [u8]) -> io::Result<bool> {
    let mut have = 0;
    while have < header.len() {
        match reader.read(&mut header[have..]) {
            Ok(0) if have == 0 => return Ok(false),
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(read) => have += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

/// Reads a body of `length` bytes, one allocation whatever pieces the other end sends it in.
fn read_body(reader: &mut impl Read, length: u32) -> io::Result<Vec<u8>> {
    let length = length as usize;
    if length == 0 || length > MAX_FRAME {
        return Err(invalid(format!("a frame of {length} bytes")));
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body)?;
    Ok(body)
}

/// Writes a frame on the pipe, under its connection's number, in one write, so frames from several threads never
/// interleave.
pub fn write_channel(writer: &mut impl Write, connection: u32, body: &[u8]) -> io::Result<()> {
    let mut frame = Vec::with_capacity(body.len() + 8);
    frame.extend_from_slice(&connection.to_be_bytes());
    frame.extend_from_slice(&length_of(body)?);
    frame.extend_from_slice(body);
    writer.write_all(&frame)?;
    writer.flush()
}

/// Reads the pipe's next frame: whose it is, and its body; `None` where the pipe ended between frames.
pub fn read_channel(reader: &mut impl Read) -> io::Result<Option<(u32, Vec<u8>)>> {
    let mut header = [0u8; 8];
    if !read_header(reader, &mut header)? {
        return Ok(None);
    }
    let connection = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    let length = u32::from_be_bytes([header[4], header[5], header[6], header[7]]);
    Ok(Some((connection, read_body(reader, length)?)))
}

/// Writes a frame on a window's stream, its length and then its body, in one write.
pub fn write_frame(writer: &mut impl Write, body: &[u8]) -> io::Result<()> {
    let mut frame = Vec::with_capacity(body.len() + 4);
    frame.extend_from_slice(&length_of(body)?);
    frame.extend_from_slice(body);
    writer.write_all(&frame)?;
    writer.flush()
}

/// Reads a window's stream's next frame: `None` where it ended between frames.
pub fn read_frame(reader: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut header = [0u8; 4];
    if !read_header(reader, &mut header)? {
        return Ok(None);
    }
    read_body(reader, u32::from_be_bytes(header)).map(Some)
}

/// Writes a message as a frame on a window's stream.
pub fn write_message(writer: &mut impl Write, message: &Value) -> io::Result<()> {
    write_frame(writer, &encode(message)?)
}

/// Reads a window's stream's next message: `None` where it ended between frames.
pub fn read_message(reader: &mut impl Read) -> io::Result<Option<Value>> {
    read_frame(reader)?.map(|body| decode(&body)).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_message_is_its_length_then_the_wires_json() {
        let mut bytes = Vec::new();
        write_message(&mut bytes, &json!({ "type": "listening", "ports": [4100] })).unwrap();
        assert_eq!(&bytes[..4], &(bytes.len() as u32 - 4).to_be_bytes());
        let mut body: Value = serde_json::from_slice(&bytes[4..]).unwrap();
        // An object's entries in any order: the wire reads them by their keys.
        body["data"]["value"]
            .as_array_mut()
            .unwrap()
            .sort_by_key(|entry| entry[0].as_str().unwrap().to_owned());
        assert_eq!(
            body,
            json!({ "version": 1, "data": { "type": "object", "value": [
                ["ports", { "type": "array", "value": [4100] }],
                ["type", "listening"],
            ] } })
        );
    }

    #[test]
    fn reads_back_what_it_wrote_and_what_the_wire_says_its_own_way() {
        let mut bytes = Vec::new();
        let message = json!({ "type": "sealed", "requestId": "r", "value": null, "nested": [[1, "two"], { "a": true }] });
        write_message(&mut bytes, &message).unwrap();
        let undefined = br#"{"version":1,"data":{"type":"object","value":[["error",{"type":"undefined","value":null}],["n",{"type":"bigint","value":"12"}]]}}"#;
        bytes.extend_from_slice(&(undefined.len() as u32).to_be_bytes());
        bytes.extend_from_slice(undefined);
        let mut reader = &bytes[..];
        assert_eq!(read_message(&mut reader).unwrap(), Some(message));
        assert_eq!(
            read_message(&mut reader).unwrap(),
            Some(json!({ "error": null, "n": "12" }))
        );
        assert_eq!(read_message(&mut reader).unwrap(), None);
    }

    #[test]
    fn says_whose_each_frame_on_the_pipe_is_before_its_length() {
        let mut pipe = Vec::new();
        let body = encode(&json!({ "type": "first-screen" })).unwrap();
        write_channel(&mut pipe, 0, &body).unwrap();
        write_channel(&mut pipe, 7, b"[0]").unwrap();
        assert_eq!(&pipe[..4], &0u32.to_be_bytes());
        assert_eq!(&pipe[4..8], &(body.len() as u32).to_be_bytes());
        let mut reader = &pipe[..];
        assert_eq!(read_channel(&mut reader).unwrap(), Some((0, body)));
        assert_eq!(
            read_channel(&mut reader).unwrap(),
            Some((7, b"[0]".to_vec()))
        );
        assert_eq!(read_channel(&mut reader).unwrap(), None);
        assert!(write_channel(&mut Vec::new(), 1, b"").is_err());
        assert!(read_channel(&mut &[0u8, 0, 0, 1, 0, 0, 0, 0][..]).is_err());
    }

    /// What encodeWire writes for a crash whose text was cut through an emoji (`'boom 😀'.slice(0, 6)`), as crashes.ts
    /// cuts a long one: half a surrogate pair, which no Rust string holds.
    const HALF_AN_EMOJI: &[u8] = br#"{"version":1,"data":{"type":"object","value":[["type","crash"],["crash",{"type":"object","value":[["message","boom \ud83d"]]}]]}}"#;

    /// What encodeWire writes for a value as deep as it takes one, its innermost at depth 64: 63 objects under the
    /// message's `crash`, each of which is three levels of JSON, deeper than serde_json reads by default.
    fn deepest(objects: usize) -> Vec<u8> {
        let mut body = String::from(
            r#"{"version":1,"data":{"type":"object","value":[["type","crash"],["crash","#,
        );
        body.push_str(&r#"{"type":"object","value":[["a","#.repeat(objects));
        body.push_str(r#""end""#);
        body.push_str(&"]]}".repeat(objects));
        body.push_str("]]}}");
        body.into_bytes()
    }

    #[test]
    fn reads_half_an_emoji_as_the_replacement_character() {
        assert!(serde_json::from_slice::<Value>(HALF_AN_EMOJI).is_err());
        assert_eq!(
            decode(HALF_AN_EMOJI).unwrap(),
            json!({ "type": "crash", "crash": { "message": "boom \u{fffd}" } })
        );
    }

    #[test]
    fn reads_a_message_as_deep_as_the_wire_takes_and_refuses_one_deeper() {
        let deep = deepest(63);
        assert!(
            serde_json::from_slice::<Value>(&deep).is_err(),
            "deeper than serde_json reads by default"
        );
        let mut value = &decode(&deep).unwrap()["crash"];
        for _ in 1..63 {
            value = &value["a"];
        }
        assert_eq!(value["a"], "end");
        assert!(decode(&deepest(64)).is_err());
    }

    #[test]
    fn finds_a_messages_type_without_reading_it() {
        assert_eq!(kind_in(HALF_AN_EMOJI), Some("crash"));
        assert_eq!(kind_in(&deepest(64)), Some("crash"));
        assert_eq!(
            kind_in(br#"{"version":1,"data":{"type":"object","value":[["type","The Token"]]}}"#),
            None
        );
        assert_eq!(kind_in(b"{"), None);
    }

    #[test]
    fn refuses_a_bare_object_an_empty_frame_and_one_cut_short() {
        assert!(decode(br#"{"version":1,"data":{"type":"listening"}}"#).is_err());
        assert!(decode(br#"{"version":2,"data":null}"#).is_err());
        assert!(read_message(&mut &[0u8, 0, 0, 0][..]).is_err());
        assert!(read_message(&mut &[0u8, 0, 0, 9, b'{'][..]).is_err());
        assert!(read_message(&mut &[0u8, 0][..]).is_err());
    }
}
