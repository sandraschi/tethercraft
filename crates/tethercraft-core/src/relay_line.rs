//! Line reader for the relay's JSON handshake, shared by the native client
//! and the WebSocket gateway.

/// Longest relay reply line accepted before the peer is treated as broken.
const MAX_RELAY_LINE: usize = 64 * 1024;

/// Read one `\n`-terminated line without consuming a byte past it. The socket
/// turns into a raw session stream right after the claim reply, and the peer's
/// first frame can arrive in the same segment as that reply. A `BufReader`
/// would swallow the frame and the handshake would hang, so this reads byte by
/// byte (relay lines are short and rare).
pub fn read_line_unbuffered(stream: &mut impl std::io::Read) -> std::io::Result<String> {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match stream.read(&mut byte) {
            Ok(0) => break,
            Ok(_) if byte[0] == b'\n' => break,
            Ok(_) if line.len() >= MAX_RELAY_LINE => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "relay line too long",
                ));
            }
            Ok(_) => line.push(byte[0]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    String::from_utf8(line).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_right_after_the_newline() {
        let mut src: &[u8] = b"{\"ok\":true}\nrest";
        assert!(read_line_unbuffered(&mut src).unwrap_or_default() == "{\"ok\":true}");
        assert!(src == b"rest");
    }

    #[test]
    fn a_closed_stream_reads_as_an_empty_line() {
        let mut src: &[u8] = b"";
        assert!(matches!(read_line_unbuffered(&mut src), Ok(l) if l.is_empty()));
    }

    #[test]
    fn an_endless_line_is_refused() {
        let long = vec![b'x'; MAX_RELAY_LINE + 2];
        let mut src: &[u8] = &long;
        assert!(read_line_unbuffered(&mut src).is_err());
    }
}
