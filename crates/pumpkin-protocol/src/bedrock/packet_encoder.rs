use std::io::{Error, Write};

use flate2::{Compress, Compression, FlushCompress, Status, write::DeflateEncoder};

use crate::{
    CompressionLevel, CompressionThreshold,
    bedrock::{BEDROCK_GAME_PACKET, SubClient},
    codec::var_uint::VarUInt,
    ser::NetworkWriteExt,
};

/// The batch travels as it is, without compressing.
const METHOD_NONE: u8 = 0xff;
/// The batch is a raw Deflate stream.
const METHOD_DEFLATE: u8 = 0x00;

/// Appends a game packet the way it goes inside a batch: length, 14-bit header and payload.
fn append_game_packet(
    batch: &mut Vec<u8>,
    packet_id: u16,
    sender: SubClient,
    target: SubClient,
    payload: &[u8],
) -> Result<(), Error> {
    let header = VarUInt(
        (u32::from(packet_id) | ((sender as u32) << 10) | ((target as u32) << 12)) & 0x3FFF,
    );
    let length = u32::try_from(header.written_size() + payload.len())
        .map_err(|_| Error::other("Bedrock game packet is too large"))?;
    batch
        .write_var_uint(&VarUInt(length))
        .map_err(|_| Error::other("Failed to write total content length"))?;
    batch
        .write_var_uint(&header)
        .map_err(|_| Error::other("Failed to write header varint"))?;
    batch.extend_from_slice(payload);
    Ok(())
}

/// Gathers the packets that leave together, so that a tick costs one compression, one encryption and
/// one datagram instead of one of each per packet. It keeps its buffers and its compressor.
#[derive(Default)]
pub struct BedrockBatch {
    packets: Vec<u8>,
    compressor: Option<(CompressionLevel, Compress)>,
}

impl BedrockBatch {
    /// Adds a packet to the ones that are waiting.
    pub fn push(
        &mut self,
        packet_id: u16,
        sender: SubClient,
        target: SubClient,
        payload: &[u8],
    ) -> Result<(), Error> {
        append_game_packet(&mut self.packets, packet_id, sender, target, payload)
    }

    /// Bytes waiting, before compressing.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.packets.len()
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.packets.is_empty()
    }

    /// Writes what was waiting to `out`, without the `0xfe` marker, and starts again.
    pub fn finish(
        &mut self,
        encoder: &BedrockBatchEncoder,
        out: &mut Vec<u8>,
    ) -> Result<(), Error> {
        let result = self.encode(encoder, out);
        self.packets.clear();
        result
    }

    fn encode(&mut self, encoder: &BedrockBatchEncoder, out: &mut Vec<u8>) -> Result<(), Error> {
        let Some((threshold, level)) = encoder.compression else {
            out.extend_from_slice(&self.packets);
            return Ok(());
        };
        if encoder.prefixed_compression {
            if self.packets.len() < threshold {
                out.push(METHOD_NONE);
                out.extend_from_slice(&self.packets);
                return Ok(());
            }
            out.push(METHOD_DEFLATE);
        }
        let compressor = match &mut self.compressor {
            Some((its_level, compressor)) if *its_level == level => {
                compressor.reset();
                compressor
            }
            other => {
                &mut other
                    .insert((level, Compress::new(Compression::new(level), false)))
                    .1
            }
        };
        // The worst case of Deflate: incompressible data in stored blocks.
        out.reserve(self.packets.len() + self.packets.len() / 1000 + 64);
        match compressor.compress_vec(&self.packets, out, FlushCompress::Finish)? {
            Status::StreamEnd => Ok(()),
            status => Err(Error::other(format!(
                "Unexpected compressor status: {status:?}"
            ))),
        }
    }
}

/// Encodes outgoing Bedrock game packets and batches them into compressed frames.
pub struct BedrockBatchEncoder {
    // compression and compression threshold
    compression: Option<(CompressionThreshold, CompressionLevel)>,
    prefixed_compression: bool,
}

impl Default for BedrockBatchEncoder {
    fn default() -> Self {
        Self::new()
    }
}

impl BedrockBatchEncoder {
    /// Creates a new uncompressed batch encoder.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            compression: None,
            prefixed_compression: true,
        }
    }

    /// Sets the compression threshold and Deflate level for batched frames.
    pub const fn set_compression(
        &mut self,
        compression_info: (CompressionThreshold, CompressionLevel),
    ) {
        self.compression = Some(compression_info);
    }

    /// Sets whether compressed batch frames include the 1-byte compression method prefix (`1.20.60+`).
    pub const fn set_prefixed_compression(&mut self, prefixed: bool) {
        self.prefixed_compression = prefixed;
    }

    /// Encodes a raw packet payload with the 14-bit Bedrock game packet header into a batch frame.
    pub fn write_game_packet(
        &self,
        packet_id: u16,
        sub_client_sender: SubClient,
        sub_client_target: SubClient,
        packet_payload: &[u8],
        mut writer: impl Write,
    ) -> Result<(), Error> {
        let mut inner_buffer = Vec::with_capacity(packet_payload.len() + 8);
        append_game_packet(
            &mut inner_buffer,
            packet_id,
            sub_client_sender,
            sub_client_target,
            packet_payload,
        )?;

        // Handle Outer Container
        writer
            .write_u8(BEDROCK_GAME_PACKET)
            .map_err(|e| Error::other(e.to_string()))?; // Bedrock Game Packet Header

        let mut data_to_write = Vec::new();

        if let Some((_threshold, level)) = self.compression {
            if self.prefixed_compression {
                data_to_write.push(METHOD_DEFLATE);
            }

            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::new(level));
            encoder.write_all(&inner_buffer)?;
            let compressed_data = encoder.finish()?;

            data_to_write.extend_from_slice(&compressed_data);
        } else {
            data_to_write.extend_from_slice(&inner_buffer);
        }

        writer.write_all(&data_to_write)?;

        Ok(())
    }

    /// Encodes a typed Bedrock clientbound packet into a batch frame and writes it.
    pub fn write_packet<P: crate::BClientPacket + ?Sized>(
        &self,
        packet: &P,
        writer: impl Write,
    ) -> Result<(), Error> {
        let mut packet_payload = Vec::new();
        packet.write_packet(&mut packet_payload)?;
        self.write_game_packet(
            P::PACKET_ID as u16,
            SubClient::Main,
            SubClient::Main,
            &packet_payload,
            writer,
        )
    }

    /// Serializes a typed Bedrock clientbound packet into an in-memory byte buffer.
    pub fn serialize_packet<P: crate::BClientPacket + ?Sized>(
        &self,
        packet: &P,
    ) -> Result<bytes::Bytes, Error> {
        let mut buf = Vec::new();
        self.write_packet(packet, &mut buf)?;
        Ok(buf.into())
    }
}

/// Encodes a typed Bedrock clientbound packet with default encoder settings.
pub fn write_packet<P: crate::BClientPacket + ?Sized>(
    packet: &P,
    writer: impl Write,
) -> Result<(), Error> {
    BedrockBatchEncoder::new().write_packet(packet, writer)
}

/// Serializes a typed Bedrock clientbound packet to bytes with default encoder settings.
pub fn serialize_packet<P: crate::BClientPacket + ?Sized>(
    packet: &P,
) -> Result<bytes::Bytes, Error> {
    BedrockBatchEncoder::new().serialize_packet(packet)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bedrock::packet_decoder::BedrockBatchDecoder;
    use std::io::Cursor;

    #[tokio::test]
    async fn bedrock_compression_cycle() -> Result<(), Box<dyn std::error::Error>> {
        let mut encoder = BedrockBatchEncoder::new();
        encoder.set_compression((256, 6));

        let packet_id = 1;
        let payload = b"Hello Bedrock Compression!";
        let mut encoded_buf = Vec::new();

        encoder.write_game_packet(
            packet_id,
            SubClient::Main,
            SubClient::Main,
            payload,
            &mut encoded_buf,
        )?;

        let mut decoder = BedrockBatchDecoder::new();
        decoder.set_compression(256);

        let decompressed_payload = decoder.get_packet_payload(encoded_buf).await?;
        let mut cursor = Cursor::new(decompressed_payload);
        let raw_packet = decoder.get_game_packet(&mut cursor)?;

        assert_eq!(raw_packet.id, packet_id as i32);
        assert_eq!(raw_packet.payload.as_ref(), payload);
        Ok(())
    }

    #[tokio::test]
    async fn a_batch_brings_back_every_packet_in_order() -> Result<(), Box<dyn std::error::Error>> {
        let mut encoder = BedrockBatchEncoder::new();
        encoder.set_compression((256, 4));
        let mut batch = BedrockBatch::default();
        // The first one is below the threshold and the others above: the batch is reused.
        for sizes in [&[3, 40][..], &[1, 700, 0, 20_000], &[300_000, 5]] {
            for (id, size) in sizes.iter().enumerate() {
                let payload = (0..*size).map(|i| (i * 7 % 251) as u8).collect::<Vec<_>>();
                batch.push(
                    id as u16 + 1,
                    SubClient::Main,
                    SubClient::SubClient0,
                    &payload,
                )?;
            }
            let raw = batch.len();
            let mut frame = vec![BEDROCK_GAME_PACKET];
            batch.finish(&encoder, &mut frame)?;
            assert!(batch.is_empty());
            assert_eq!(frame[1] == METHOD_NONE, raw < 256);

            let mut decoder = BedrockBatchDecoder::new();
            decoder.set_compression(256);
            let mut cursor = Cursor::new(decoder.get_packet_payload(frame).await?);
            for (id, size) in sizes.iter().enumerate() {
                let decoded = decoder.get_game_packet_with_subclient(&mut cursor)?;
                assert_eq!(decoded.packet.id, id as i32 + 1);
                assert_eq!(decoded.target_sub_client, SubClient::SubClient0);
                assert_eq!(decoded.packet.payload.len(), *size);
                assert!(
                    decoded
                        .packet
                        .payload
                        .iter()
                        .enumerate()
                        .all(|(i, byte)| *byte == (i * 7 % 251) as u8)
                );
            }
            assert_eq!(cursor.position() as usize, cursor.get_ref().len());
        }
        Ok(())
    }

    #[tokio::test]
    async fn an_old_client_gets_the_batch_without_the_method()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut encoder = BedrockBatchEncoder::new();
        encoder.set_compression((256, 4));
        encoder.set_prefixed_compression(false);
        let mut batch = BedrockBatch::default();
        batch.push(9, SubClient::Main, SubClient::Main, b"short")?;
        let mut frame = vec![BEDROCK_GAME_PACKET];
        batch.finish(&encoder, &mut frame)?;

        let mut decoder = BedrockBatchDecoder::new();
        decoder.set_compression(256);
        decoder.set_prefixed_compression(false);
        let mut cursor = Cursor::new(decoder.get_packet_payload(frame).await?);
        let packet = decoder.get_game_packet(&mut cursor)?;
        assert_eq!((packet.id, packet.payload.as_ref()), (9, &b"short"[..]));
        Ok(())
    }

    #[tokio::test]
    async fn bedrock_unprefixed_compression_cycle() -> Result<(), Box<dyn std::error::Error>> {
        let mut encoder = BedrockBatchEncoder::new();
        encoder.set_compression((256, 6));
        encoder.set_prefixed_compression(false);

        let packet_id = 300;
        let payload = b"Legacy pre-1.20.60 Bedrock batch";
        let mut encoded_buf = Vec::new();
        encoder.write_game_packet(
            packet_id,
            SubClient::Main,
            SubClient::Main,
            payload,
            &mut encoded_buf,
        )?;

        let mut decoder = BedrockBatchDecoder::new();
        decoder.set_compression(256);
        decoder.set_prefixed_compression(false);

        let decompressed_payload = decoder.get_packet_payload(encoded_buf).await?;
        let mut cursor = Cursor::new(decompressed_payload);
        let raw_packet = decoder.get_game_packet(&mut cursor)?;

        assert_eq!(raw_packet.id, i32::from(packet_id));
        assert_eq!(raw_packet.payload.as_ref(), payload);
        Ok(())
    }
}
