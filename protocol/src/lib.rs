use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub struct MousePacket {
    pub seq: u32,
    pub capture_timestamp_us: u64,
    pub dx: i16,
    pub dy: i16,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Packet {
    Mouse(MousePacket),
    PingRequest { timestamp_us: u64 },
    PingResponse { timestamp_us: u64 },
}

impl Packet {
    /// Serializes the packet using bincode.
    pub fn serialize(&self) -> Result<Vec<u8>, bincode::Error> {
        bincode::serialize(self)
    }

    /// Deserializes the packet using bincode.
    pub fn deserialize(bytes: &[u8]) -> Result<Self, bincode::Error> {
        bincode::deserialize(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mouse_serialization() {
        let packet = Packet::Mouse(MousePacket {
            seq: 42,
            capture_timestamp_us: 1_234_567_890,
            dx: -15,
            dy: 200,
        });

        let bytes = packet.serialize().expect("Failed to serialize");
        let deserialized = Packet::deserialize(&bytes).expect("Failed to deserialize");
        assert_eq!(packet, deserialized);
    }

    #[test]
    fn test_ping_request_serialization() {
        let packet = Packet::PingRequest { timestamp_us: 55555 };
        let bytes = packet.serialize().unwrap();
        let deserialized = Packet::deserialize(&bytes).unwrap();
        assert_eq!(packet, deserialized);
    }

    #[test]
    fn test_ping_response_serialization() {
        let packet = Packet::PingResponse { timestamp_us: 55555 };
        let bytes = packet.serialize().unwrap();
        let deserialized = Packet::deserialize(&bytes).unwrap();
        assert_eq!(packet, deserialized);
    }

    #[test]
    fn test_invalid_packet_handling() {
        // Too short buffer
        let bytes = vec![0u8; 2];
        let result = Packet::deserialize(&bytes);
        assert!(result.is_err());

        // Completely empty buffer
        let bytes: Vec<u8> = vec![];
        let result = Packet::deserialize(&bytes);
        assert!(result.is_err());
    }
}
