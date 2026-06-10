use clap::Parser;
use mac_agent::metrics::MetricsEngine;
use protocol::Packet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::UdpSocket;
use tokio::sync::{Mutex, RwLock};
use tokio::time;

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Port to listen on
    #[arg(short, long, default_value_t = 45888)]
    port: u16,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    
    let socket = Arc::new(UdpSocket::bind(format!("0.0.0.0:{}", args.port)).await?);
    println!("HyperHID Mac Agent (Phase 2) listening on port {}", args.port);

    fs::create_dir_all("logs")?;
    let mut csv_file = OpenOptions::new()
        .create(true)
        .append(true)
        .open("logs/rtt.csv")?;
    
    // Write header if the file is new/empty
    if csv_file.metadata()?.len() == 0 {
        writeln!(csv_file, "timestamp,p50,p95,p99,jitter,loss")?;
    }

    let engine = Arc::new(Mutex::new(MetricsEngine::new(2000))); // Cap at 2000 RTT samples
    let active_sender: Arc<RwLock<Option<SocketAddr>>> = Arc::new(RwLock::new(None));

    let socket_recv = socket.clone();
    let engine_recv = engine.clone();
    let sender_recv = active_sender.clone();

    // UDP Receiver task
    tokio::spawn(async move {
        let mut buf = [0u8; 1024];
        loop {
            if let Ok((len, addr)) = socket_recv.recv_from(&mut buf).await {
                // Update active sender
                let current_sender = *sender_recv.read().await;
                if current_sender != Some(addr) {
                    *sender_recv.write().await = Some(addr);
                    println!("Discovered Windows Agent at: {}", addr);
                }

                if let Ok(packet) = Packet::deserialize(&buf[..len]) {
                    let mut eng = engine_recv.lock().await;
                    match packet {
                        Packet::Mouse(m) => {
                            eng.record_mouse_packet(m.seq);
                        }
                        Packet::PingResponse { timestamp_us } => {
                            let now = SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_micros() as u64;
                            let rtt_us = now.saturating_sub(timestamp_us);
                            eng.record_rtt(rtt_us);
                        }
                        Packet::PingRequest { .. } => {
                            // Ignored: Mac initiates pings, shouldn't receive requests in Phase 2
                        }
                    }
                }
            }
        }
    });

    // Ping Sender task (100 Hz)
    let socket_ping = socket.clone();
    let sender_ping = active_sender.clone();
    tokio::spawn(async move {
        let mut ping_interval = time::interval(Duration::from_millis(10)); // 100 Hz
        loop {
            ping_interval.tick().await;
            if let Some(target) = *sender_ping.read().await {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_micros() as u64;
                let ping = Packet::PingRequest { timestamp_us: now };
                if let Ok(bytes) = ping.serialize() {
                    let _ = socket_ping.send_to(&bytes, target).await;
                }
            }
        }
    });

    // Metrics & CSV Reporter task (1 Hz)
    let mut report_interval = time::interval(Duration::from_secs(1));
    loop {
        report_interval.tick().await;
        
        let summary = {
            let mut eng = engine.lock().await;
            eng.take_summary()
        };

        // Print to console
        println!(
            "RTT: [P50: {}us | P95: {}us | P99: {}us] Jitter: {:.2}us | Loss: {} | Rx: {}",
            summary.p50_rtt_us,
            summary.p95_rtt_us,
            summary.p99_rtt_us,
            summary.jitter_us,
            summary.packets_lost,
            summary.packets_received
        );

        // Append to CSV
        let now_sec = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        
        let _ = writeln!(
            csv_file,
            "{},{},{},{},{:.2},{}",
            now_sec,
            summary.p50_rtt_us,
            summary.p95_rtt_us,
            summary.p99_rtt_us,
            summary.jitter_us,
            summary.packets_lost
        );
    }
}
