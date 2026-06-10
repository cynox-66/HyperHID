use clap::Parser;
use protocol::{MousePacket, Packet};
use rand::Rng;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::UdpSocket;
use tokio::time;

#[derive(Parser, Debug)]
#[command(author, version, about = "HyperHID Windows Agent — Phase 2 network probe")]
struct Args {
    /// Target host IP (e.g. 192.168.1.5)
    #[arg(short = 'H', long)]
    host: String,

    /// Target port
    #[arg(short, long, default_value_t = 45888)]
    port: u16,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    
    // Bind to any local port
    let socket = Arc::new(UdpSocket::bind("0.0.0.0:0").await?);
    let target_addr: SocketAddr = format!("{}:{}", args.host, args.port)
        .parse()
        .map_err(|e| format!("Invalid target address '{}:{}': {}", args.host, args.port, e))?;
    
    println!("HyperHID Windows Agent (Phase 2) started.");
    println!("Target Mac Agent: {}", target_addr);

    let mouse_packets_sent = Arc::new(AtomicU64::new(0));
    let ping_requests_received = Arc::new(AtomicU64::new(0));
    let ping_responses_sent = Arc::new(AtomicU64::new(0));
    let send_errors = Arc::new(AtomicU64::new(0));

    let socket_recv = socket.clone();
    let pings_recv = ping_requests_received.clone();
    let pings_sent = ping_responses_sent.clone();
    let errs_recv = send_errors.clone();

    // Spawn Ping response handler
    tokio::spawn(async move {
        let mut buf = [0u8; 1024];
        loop {
            match socket_recv.recv_from(&mut buf).await {
                Ok((len, addr)) => {
                    match Packet::deserialize(&buf[..len]) {
                        Ok(Packet::PingRequest { timestamp_us }) => {
                            pings_recv.fetch_add(1, Ordering::Relaxed);
                            
                            let resp = Packet::PingResponse { timestamp_us };
                            if let Ok(bytes) = resp.serialize() {
                                if socket_recv.send_to(&bytes, addr).await.is_ok() {
                                    pings_sent.fetch_add(1, Ordering::Relaxed);
                                } else {
                                    errs_recv.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        }
                        Ok(_) => {
                            // Ignore non-ping packets (shouldn't happen in Phase 2)
                        }
                        Err(_) => {
                            // Malformed packet — silently drop
                        }
                    }
                }
                Err(e) => {
                    eprintln!("[ERROR] recv_from failed: {}", e);
                }
            }
        }
    });

    let mut seq = 0u32;
    let mut interval = time::interval(Duration::from_millis(1)); // 1000 Hz

    let mouse_sent_clone = mouse_packets_sent.clone();
    let errs_main = send_errors.clone();
    let socket_send = socket.clone();

    // Spawn Diagnostics printer
    tokio::spawn(async move {
        let mut diag_interval = time::interval(Duration::from_secs(5));
        loop {
            diag_interval.tick().await;
            println!("[Diagnostics] Mouse Sent: {} | Ping Recv: {} | Ping Sent: {} | Send Errs: {}", 
                mouse_packets_sent.load(Ordering::Relaxed),
                ping_requests_received.load(Ordering::Relaxed),
                ping_responses_sent.load(Ordering::Relaxed),
                send_errors.load(Ordering::Relaxed)
            );
        }
    });

    // Pre-create RNG outside the hot loop to avoid per-iteration overhead
    let mut rng = rand::thread_rng();

    // Main loop: 1000Hz simulated mouse generation
    loop {
        interval.tick().await;

        let dx: i16 = rng.gen_range(-5..=5);
        let dy: i16 = rng.gen_range(-5..=5);

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros() as u64;

        let mouse_packet = Packet::Mouse(MousePacket {
            seq,
            capture_timestamp_us: now,
            dx,
            dy,
        });

        if let Ok(bytes) = mouse_packet.serialize() {
            if socket_send.send_to(&bytes, target_addr).await.is_ok() {
                mouse_sent_clone.fetch_add(1, Ordering::Relaxed);
            } else {
                errs_main.fetch_add(1, Ordering::Relaxed);
            }
        }
        
        seq = seq.wrapping_add(1);
    }
}
