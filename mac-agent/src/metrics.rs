use std::collections::VecDeque;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct MetricsSummary {
    pub p50_rtt_us: u64,
    pub p95_rtt_us: u64,
    pub p99_rtt_us: u64,
    pub min_rtt_us: u64,
    pub max_rtt_us: u64,
    pub packets_received: u64,
    pub packets_lost: u64,
    pub duplicate_packets: u64,
    pub out_of_order_packets: u64,
    pub jitter_us: f64,
    pub rtt_sample_count: usize,
}

pub struct MetricsEngine {
    rtts: VecDeque<u64>,
    max_capacity: usize,

    // Tracking state for Mouse packets
    expected_seq: Option<u32>,

    // Per-window counters (reset on take_summary)
    window_packets_received: u64,
    window_packets_lost: u64,
    window_duplicate_packets: u64,
    window_out_of_order_packets: u64,

    // RFC3550 Jitter state (persists across windows)
    jitter_us: f64,
    last_transit: Option<i64>,
}

impl MetricsEngine {
    pub fn new(max_capacity: usize) -> Self {
        Self {
            rtts: VecDeque::with_capacity(max_capacity),
            max_capacity,
            expected_seq: None,
            window_packets_received: 0,
            window_packets_lost: 0,
            window_duplicate_packets: 0,
            window_out_of_order_packets: 0,
            jitter_us: 0.0,
            last_transit: None,
        }
    }

    /// Records a received mouse packet sequence number for loss/ordering tracking.
    pub fn record_mouse_packet(&mut self, seq: u32) {
        self.window_packets_received += 1;

        if let Some(expected) = self.expected_seq {
            if seq == expected {
                // In order — advance expectation
                self.expected_seq = Some(seq.wrapping_add(1));
            } else if seq > expected {
                // seq > expected — gap detected
                // Check for sender restart (massive forward jump)
                let gap = seq.wrapping_sub(expected);
                if gap > u32::MAX / 2 {
                    // Sender likely restarted — reset tracking
                    self.expected_seq = Some(seq.wrapping_add(1));
                } else {
                    // Normal gap — packets were lost
                    self.window_packets_lost += gap as u64;
                    self.expected_seq = Some(seq.wrapping_add(1));
                }
            } else {
                // seq < expected — either duplicate, OOO, or rollover
                let behind = expected.wrapping_sub(seq);
                if behind > u32::MAX / 2 {
                    // Rollover: seq wrapped around past 0
                    let gap = seq.wrapping_sub(expected);
                    self.window_packets_lost += gap as u64;
                    self.expected_seq = Some(seq.wrapping_add(1));
                } else {
                    // Packet arrived late (out of order) or is a duplicate
                    // We can't distinguish perfectly, but any seq < expected is OOO/dup
                    self.window_out_of_order_packets += 1;
                }
            }
        } else {
            // First packet — establish baseline
            self.expected_seq = Some(seq.wrapping_add(1));
        }
    }

    /// Records an RTT measurement from a ping/pong cycle.
    pub fn record_rtt(&mut self, rtt_us: u64) {
        if self.rtts.len() == self.max_capacity {
            self.rtts.pop_front();
        }
        self.rtts.push_back(rtt_us);

        // RFC3550 Jitter: J(i) = J(i-1) + (|D(i-1,i)| - J(i-1)) / 16
        // We approximate transit using RTT/2 as a proxy
        let transit = rtt_us as i64;
        
        if let Some(last_transit) = self.last_transit {
            let d = (transit - last_transit).unsigned_abs() as f64;
            self.jitter_us += (d - self.jitter_us) / 16.0;
        }
        self.last_transit = Some(transit);
    }

    /// Takes a summary of the current reporting window and resets window counters.
    /// RTT samples are consumed. Jitter EWMA state persists across windows.
    pub fn take_summary(&mut self) -> MetricsSummary {
        let mut sorted: Vec<u64> = self.rtts.iter().copied().collect();
        sorted.sort_unstable();

        let count = sorted.len();
        
        let (p50, p95, p99, min, max) = if count == 0 {
            (0, 0, 0, 0, 0)
        } else {
            let p50_idx = ((count as f64 * 0.50).ceil() as usize).saturating_sub(1);
            let p95_idx = ((count as f64 * 0.95).ceil() as usize).saturating_sub(1);
            let p99_idx = ((count as f64 * 0.99).ceil() as usize).saturating_sub(1);
            (
                sorted[p50_idx.min(count - 1)],
                sorted[p95_idx.min(count - 1)],
                sorted[p99_idx.min(count - 1)],
                sorted[0],
                sorted[count - 1],
            )
        };

        let summary = MetricsSummary {
            p50_rtt_us: p50,
            p95_rtt_us: p95,
            p99_rtt_us: p99,
            min_rtt_us: min,
            max_rtt_us: max,
            packets_received: self.window_packets_received,
            packets_lost: self.window_packets_lost,
            duplicate_packets: self.window_duplicate_packets,
            out_of_order_packets: self.window_out_of_order_packets,
            jitter_us: self.jitter_us,
            rtt_sample_count: count,
        };

        // Reset per-window state
        self.rtts.clear();
        self.window_packets_received = 0;
        self.window_packets_lost = 0;
        self.window_duplicate_packets = 0;
        self.window_out_of_order_packets = 0;

        summary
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
        assert_eq!(summary.min_rtt_us, 1);
        assert_eq!(summary.max_rtt_us, 100);
        assert_eq!(summary.rtt_sample_count, 100);
        assert_eq!(engine.rtts.len(), 0);
    }

    #[test]
    fn test_rtt_single_sample() {
        let mut engine = MetricsEngine::new(100);
        engine.record_rtt(42);

        let summary = engine.take_summary();
        assert_eq!(summary.p50_rtt_us, 42);
        assert_eq!(summary.p95_rtt_us, 42);
        assert_eq!(summary.p99_rtt_us, 42);
        assert_eq!(summary.rtt_sample_count, 1);
    }

    #[test]
    fn test_rtt_empty() {
        let mut engine = MetricsEngine::new(100);
        let summary = engine.take_summary();
        assert_eq!(summary.p50_rtt_us, 0);
        assert_eq!(summary.rtt_sample_count, 0);
    }

    #[test]
    fn test_packet_loss() {
        let mut engine = MetricsEngine::new(100);
        
        engine.record_mouse_packet(1);
        engine.record_mouse_packet(3);  // skipped 2 → 1 lost
        engine.record_mouse_packet(6);  // skipped 4,5 → 2 lost

        let summary = engine.take_summary();
        assert_eq!(summary.packets_received, 3);
        assert_eq!(summary.packets_lost, 3); // 1 + 2
    }

    #[test]
    fn test_out_of_order_packets() {
        let mut engine = MetricsEngine::new(100);
        
        engine.record_mouse_packet(1);
        engine.record_mouse_packet(3);  // gap of 1
        engine.record_mouse_packet(2);  // late arrival → OOO

        let summary = engine.take_summary();
        assert_eq!(summary.out_of_order_packets, 1);
        assert_eq!(summary.packets_lost, 1); // seq 2 was "lost" when 3 arrived
    }

    #[test]
    fn test_window_resets() {
        let mut engine = MetricsEngine::new(100);
        
        engine.record_mouse_packet(1);
        engine.record_mouse_packet(3); // 1 lost
        
        let s1 = engine.take_summary();
        assert_eq!(s1.packets_received, 2);
        assert_eq!(s1.packets_lost, 1);

        // Next window: counters should be zero
        engine.record_mouse_packet(4);
        let s2 = engine.take_summary();
        assert_eq!(s2.packets_received, 1);
        assert_eq!(s2.packets_lost, 0);
    }

    #[test]
    fn test_jitter_calculations() {
        let mut engine = MetricsEngine::new(100);
        
        engine.record_rtt(100);
        engine.record_rtt(100);
        engine.record_rtt(100);
        
        let summary1 = engine.take_summary();
        assert_eq!(summary1.jitter_us, 0.0);

        // Jitter EWMA state persists — new RTT values produce jitter
        engine.record_rtt(100);
        engine.record_rtt(150);
        
        let summary2 = engine.take_summary();
        assert!(summary2.jitter_us > 0.0);
    }

    #[test]
    fn test_rtt_capacity_eviction() {
        let mut engine = MetricsEngine::new(5);
        
        for i in 1..=10 {
            engine.record_rtt(i * 100);
        }

        // Only last 5 should remain
        let summary = engine.take_summary();
        assert_eq!(summary.rtt_sample_count, 5);
        assert_eq!(summary.min_rtt_us, 600);
        assert_eq!(summary.max_rtt_us, 1000);
    }

    #[test]
    fn test_first_packet_not_zero() {
        // Sender may start at seq != 0
        let mut engine = MetricsEngine::new(100);
        engine.record_mouse_packet(100);
        engine.record_mouse_packet(101);
        engine.record_mouse_packet(102);
        
        let summary = engine.take_summary();
        assert_eq!(summary.packets_received, 3);
        assert_eq!(summary.packets_lost, 0);
    }
}
