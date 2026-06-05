#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetricType {
    Temperature = 1,
    Frequency = 2,
    Load = 3,
    ScreenState = 4,
}

/// Builds a 64-byte packet for the ID-COOLING display protocol.
///
/// Packet Format:
/// - Byte 0: 0x55 (Magic byte 1)
/// - Byte 1: 0xBB (Magic byte 2)
/// - Byte 2: 2 (Length of value in bytes)
/// - Byte 3: MetricType (1 = Temp, 2 = Freq, 3 = Load, 4 = ScreenState)
/// - Byte 4: Value High Byte
/// - Byte 5: Value Low Byte
/// - Byte 6: Checksum (Sum of bytes 0..6 modulo 256)
/// - Bytes 7..64: Padding (0x00)
pub fn build_packet(packet_flag: u8, value: u16) -> [u8; 64] {
    let mut packet = [0u8; 64];
    packet[0] = 0x55; // Header
    packet[1] = 0xBB; // Header
    packet[2] = 0x02; // Length
    packet[3] = packet_flag; // Flag / Metric Type
    packet[4] = (value >> 8) as u8; // Value High
    packet[5] = (value & 0xFF) as u8; // Value Low

    let mut sum: u32 = 0;
    for i in 0..6 {
        sum += packet[i] as u32;
    }
    packet[6] = (sum & 0xFF) as u8;

    packet
}

/// Builds a packet to turn the screen on or off.
pub fn build_screen_state_packet(on: bool) -> [u8; 64] {
    build_packet(MetricType::ScreenState as u8, if on { 1 } else { 0 })
}
