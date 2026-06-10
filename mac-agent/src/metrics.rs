use std::collections::VecDeque;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct MetricsSummary {
    pub p50_rtt_us: u64,
    pub p95_rtt_us: u64,
    pub p99_rtt_us: u64,
    pub packets_received: u64,
    pub packets_lost: u64,
    pub duplicate_packets: u64,
    pub out_of_order_packets: u64,
    pub jitter_us: f64,
}

pub struct MetricsEngine {
    rtts: VecDeque<u64>,
    max_capacity: usize,

    // Tracking state for Mouse packets
    expected_seq: Option<u32>,

    // Counters
    packets_received: u64,
    packets_lost: u64,
    duplicate_packets: u64,
    out_of_order_packets: u64,

    // RFC3550 Jitter state
    jitter_us: f64,
    last_transit: Option<i64>,
}

impl MetricsEngine {
    pub fn new(max_capacity: usize) -> Self {
        Self {
            rtts: VecDeque::with_capacity(max_capacity),
            max_capacity,
            expected_seq: None,
            packets_received: 0,
            packets_lost: 0,
            duplicate_packets: 0,
            out_of_order_packets: 0,
            jitter_us: 0.0,
            last_transit: None,
        }
    }

    /// Records a received mouse packet sequence number for loss tracking.
    pub fn record_mouse_packet(&mut self, seq: u32) {
        self.packets_received += 1;

        if let Some(expected) = self.expected_seq {
            if seq == expected {
                // In order
                self.expected_seq = Some(seq.wrapping_add(1));
            } else if seq < expected {
                // Could be duplicate, OOO, or a sequence rollover.
                if expected - seq > (u32::MAX / 2) {
                    // Rollover occurred
                    let lost = seq.wrapping_sub(expected);
                    self.packets_lost += lost as u64;
                    self.expected_seq = Some(seq.wrapping_add(1));
                } else if seq == expected - 1 {
                    // Duplicate
                    self.duplicate_packets += 1;
                } else {
                    // General out of order
                    self.out_of_order_packets += 1;
                }
            } else {
                // seq > expected -> missing packets
                if seq - expected > (u32::MAX / 2) {
                    // Sender restarted or went back in time
                    self.expected_seq = Some(seq.wrapping_add(1));
                } else {
                    let lost = seq - expected;
                    self.packets_lost += lost as u64;
                    self.expected_seq = Some(seq.wrapping_add(1));
                }
            }
        } else {
            // First packet
            self.expected_seq = Some(seq.wrapping_add(1));
        }
    }

    /// Records an RTT measurement from a ping/pong cycle.
    pub fn record_rtt(&mut self, rtt_us: u64) {
        if self.rtts.len() == self.max_capacity {
            self.rtts.pop_front();
        }
        self.rtts.push_back(rtt_us);

        // RFC3550 Jitter calculation based on transit difference proxy (RTT difference)
        let transit = rtt_us as i64;
        
        if let Some(last_transit) = self.last_transit {
            let d = (transit - last_transit).abs() as f64;
            self.jitter_us += (d - self.jitter_us) / 16.0;
        }
        self.last_transit = Some(transit);
    }

    /// Takes a summary of the current statistics and clears the RTTs.
    pub fn take_summary(&mut self) -> MetricsSummary {
        let mut sorted: Vec<u64> = self.rtts.iter().copied().collect();
        sorted.sort_unstable();

        let count = sorted.len();
        
        let (p50, p95, p99) = if count == 0 {
            (0, 0, 0)
        } else {
            let p50_idx = (count as f64 * 0.50).ceil() as usize - 1;
            let p95_idx = (count as f64 * 0.95).ceil() as usize - 1;
            let p99_idx = (count as f64 * 0.99).ceil() as usize - 1;
            (
                sorted[p50_idx.clamp(0, count - 1)],
                sorted[p95_idx.clamp(0, count - 1)],
                sorted[p99_idx.clamp(0, count - 1)],
            )
        };

        self.rtts.clear();

        MetricsSummary {
            p50_rtt_us: p50,
            p95_rtt_us: p95,
            p99_rtt_us: p99,
            packets_received: self.packets_received,
            packets_lost: self.packets_lost,
            duplicate_packets: self.duplicate_packets,
            out_of_order_packets: self.out_of_order_packets,
            jitter_us: self.jitter_us,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rtt_percentiles() {
        let mut engine = MetricsEngine::new(100);
        
        for i in 1..=100 {
            engine.record_rtt(i as u64);
        }

        let summary = engine.take_summary();
        assert_eq!(summary.p50_rtt_us, 50); 
        assert_eq!(summary.p95_rtt_us, 95); 
        assert_eq!(summary.p99_rtt_us, 99); 
        assert_eq!(engine.rtts.len(), 0);
    }

    #[test]
    fn test_packet_loss() {
        let mut engine = MetricsEngine::new(100);
        
        engine.record_mouse_packet(1);
        engine.record_mouse_packet(3);
        engine.record_mouse_packet(6);

        let summary = engine.take_summary();
        assert_eq!(summary.packets_received, 3);
        assert_eq!(summary.packets_lost, 3);
    }

    #[test]
    fn test_duplicate_packets() {
        let mut engine = MetricsEngine::new(100);
        
        engine.record_mouse_packet(1);
        engine.record_mouse_packet(2);
        engine.record_mouse_packet(2);
        
        let summary = engine.take_summary();
        assert_eq!(summary.duplicate_packets, 1);
    }

    #[test]
    fn test_out_of_order_packets() {
        let mut engine = MetricsEngine::new(100);
        
        engine.record_mouse_packet(1);
        engine.record_mouse_packet(3);
        engine.record_mouse_packet(2); 

        let summary = engine.take_summary();
        assert_eq!(summary.out_of_order_packets, 1);
        assert_eq!(summary.packets_lost, 1); 
    }

    #[test]
    fn test_jitter_calculations() {
        let mut engine = MetricsEngine::new(100);
        
        engine.record_rtt(100);
        engine.record_rtt(100);
        engine.record_rtt(100);
        
        let summary1 = engine.take_summary();
        assert_eq!(summary1.jitter_us, 0.0);

        engine.record_rtt(100);
        engine.record_rtt(150);
        
        let summary2 = engine.take_summary();
        assert!(summary2.jitter_us > 0.0);
    }
}
