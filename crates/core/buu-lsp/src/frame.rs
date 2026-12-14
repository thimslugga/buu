//! The framing of LSP messages: a `Content-Length` header, a blank line, and JSON.

use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The longest message that the reader accepts.
const MAX_MESSAGE: usize = 32 * 1024 * 1024;

/// Reads one message. `None` at the end of the stream.
///
/// # Errors
///
/// Returns an error for a bad header, a message that is too long, or bad JSON.
pub async fn read_message<R: AsyncBufRead + Unpin>(
    reader: &mut R,
) -> std::io::Result<Option<Value>> {
    let mut length: Option<usize> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).await? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            if length.is_some() {
                break;
            }
            continue;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = Some(
                value
                    .trim()
                    .parse()
                    .map_err(|_| bad("bad Content-Length"))?,
            );
        }
    }
    let length = length.ok_or_else(|| bad("no Content-Length"))?;
    if length > MAX_MESSAGE {
        return Err(bad("message too long"));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).await?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|e| bad(&e.to_string()))
}

/// Writes one message.
///
/// # Errors
///
/// Returns the error of the writer.
pub async fn write_message<W: AsyncWrite + Unpin>(
    writer: &mut W,
    message: &Value,
) -> std::io::Result<()> {
    let body = message.to_string();
    writer
        .write_all(format!("Content-Length: {}\r\n\r\n", body.len()).as_bytes())
        .await?;
    writer.write_all(body.as_bytes()).await?;
    writer.flush().await
}

fn bad(why: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, why.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::BufReader;

    #[tokio::test]
    async fn two_messages_in_one_read_and_a_message_in_two_parts() {
        let one = json!({"a": 1}).to_string();
        let two = json!({"b": "é"}).to_string();
        let frame = |b: &str| format!("Content-Length: {}\r\n\r\n{b}", b.len());
        let all = format!("{}{}", frame(&one), frame(&two));
        let (mut client, server) = tokio::io::duplex(8);
        let writer = tokio::spawn(async move {
            // Small pieces, so that a header and a body arrive split.
            for chunk in all.as_bytes().chunks(5) {
                client.write_all(chunk).await.unwrap();
            }
        });
        let mut reader = BufReader::new(server);
        assert_eq!(
            read_message(&mut reader).await.unwrap(),
            Some(json!({"a": 1}))
        );
        assert_eq!(
            read_message(&mut reader).await.unwrap(),
            Some(json!({"b": "é"}))
        );
        writer.await.unwrap();
        assert_eq!(read_message(&mut reader).await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_message_round_trips_and_a_bad_header_is_an_error() {
        let mut buf = Vec::new();
        write_message(&mut buf, &json!({"id": 1})).await.unwrap();
        let mut reader = BufReader::new(&buf[..]);
        assert_eq!(
            read_message(&mut reader).await.unwrap(),
            Some(json!({"id": 1}))
        );
        let mut bad = BufReader::new(&b"Content-Length: x\r\n\r\n"[..]);
        assert!(read_message(&mut bad).await.is_err());
        let mut long = BufReader::new(&b"Content-Length: 99999999999\r\n\r\n"[..]);
        assert!(read_message(&mut long).await.is_err());
    }
}
