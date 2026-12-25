//! Packet framing, VarInt buffering, AES-128-CFB8 stream encryption, and zlib compression.

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::{ProtoError, decode_compressed, frame_compressed, frame_uncompressed, read_varint};

use super::VanillaClientConn;

impl VanillaClientConn {
    /// Read available bytes from the TCP stream into `self.rx_buf` (cancel-safe: any bytes
    /// returned by `read()` are immediately decrypted and retained in `self.rx_buf`).
    async fn read_more_into_rx_buf(&mut self) -> Result<(), ProtoError> {
        let mut tmp = [0u8; 8192];
        let n = self
            .stream
            .read(&mut tmp)
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))?;
        if n == 0 {
            return Err(ProtoError::UnexpectedEof);
        }
        let chunk = &mut tmp[..n];
        if let Some(dec) = self.cipher_rx.as_mut() {
            dec.decrypt_in_place(chunk);
        }
        self.rx_buf.extend_from_slice(chunk);
        Ok(())
    }

    /// Try to parse one complete framed (and decompressed if enabled) packet from `self.rx_buf`.
    /// Returns `Ok(None)` when more bytes are needed without consuming partial frame data.
    fn try_parse_buffered_packet(&mut self) -> Result<Option<(i32, Vec<u8>)>, ProtoError> {
        let avail = &self.rx_buf[self.rx_pos..];
        let mut num_read = 0u32;
        let mut frame_len_u32 = 0u32;
        let mut header_len = 0usize;
        let mut got_len = false;
        for &byte in avail {
            if num_read >= 5 {
                return Err(ProtoError::VarIntTooLong);
            }
            frame_len_u32 |= ((byte & 0x7F) as u32) << (7 * num_read);
            num_read += 1;
            header_len += 1;
            if (byte & 0x80) == 0 {
                got_len = true;
                break;
            }
        }
        if !got_len {
            if num_read >= 5 {
                return Err(ProtoError::VarIntTooLong);
            }
            return Ok(None);
        }

        let frame_len = frame_len_u32 as i32;
        if frame_len <= 0 || frame_len > 16 * 1024 * 1024 {
            return Err(ProtoError::Io(format!("invalid frame length: {frame_len}")));
        }

        let body_start = self
            .rx_pos
            .checked_add(header_len)
            .ok_or(ProtoError::UnexpectedEof)?;
        let body_end = body_start
            .checked_add(frame_len as usize)
            .ok_or(ProtoError::UnexpectedEof)?;
        if body_end > self.rx_buf.len() {
            return Ok(None);
        }

        let raw = self.rx_buf[body_start..body_end].to_vec();
        self.rx_pos = body_end;
        if self.rx_pos == self.rx_buf.len() {
            self.rx_buf.clear();
            self.rx_pos = 0;
        } else if self.rx_pos >= 65536 && self.rx_pos * 2 >= self.rx_buf.len() {
            self.rx_buf.drain(..self.rx_pos);
            self.rx_pos = 0;
        }

        let payload = if self.compression_threshold.is_some() {
            decode_compressed(&raw)?
        } else {
            raw
        };

        let mut cursor = 0;
        let packet_id = read_varint(&payload, &mut cursor)?;
        Ok(Some((packet_id, payload[cursor..].to_vec())))
    }

    /// Encode & send a single packet payload (transparently AES-128/CFB8 encrypted if active).
    pub async fn send_raw(&mut self, payload: &[u8]) -> Result<(), ProtoError> {
        let mut frame = match self.compression_threshold {
            Some(threshold) => frame_compressed(payload, threshold)?,
            None => frame_uncompressed(payload),
        };
        if let Some(enc) = self.cipher_tx.as_mut() {
            enc.encrypt_in_place(&mut frame);
        }
        self.stream
            .write_all(&frame)
            .await
            .map_err(|e| ProtoError::Io(e.to_string()))
    }

    /// Read the next framed (and decrypted/decompressed if enabled) packet `(packet_id, body)`.
    ///
    /// Cancel-safe: safe to wrap in `tokio::time::timeout(...)`. Any bytes already read and
    /// decrypted remain buffered in `self.rx_buf` so AES-128/CFB8 stream alignment is preserved.
    pub async fn recv_packet(&mut self) -> Result<(i32, Vec<u8>), ProtoError> {
        loop {
            if let Some(pkt) = self.try_parse_buffered_packet()? {
                return Ok(pkt);
            }
            self.read_more_into_rx_buf().await?;
        }
    }
}
