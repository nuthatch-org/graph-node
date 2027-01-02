//! Needs the unit test services: PostgreSQL and IPFS on localhost:5001.

use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const DEADLINE: Duration = Duration::from_secs(60);

struct Node(Child);

impl Drop for Node {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn assert_exits_cleanly_on(signal: &str) {
    let postgres = std::env::var("THEGRAPH_STORE_POSTGRES_DIESEL_URL")
        .expect("THEGRAPH_STORE_POSTGRES_DIESEL_URL is set");
    let http_port = free_port();

    let mut node = Node(
        Command::new(env!("CARGO_BIN_EXE_graph-node"))
            .args(["--node-id", "shutdown_test", "--ipfs", "127.0.0.1:5001"])
            .args(["--postgres-url", &postgres])
            .args(["--ethereum-rpc", "shutdowntest:http://127.0.0.1:1"])
            .args(["--http-port", &http_port.to_string()])
            .args(["--index-node-port", "0", "--admin-port", "0"])
            .args(["--metrics-port", "0"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );

    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", http_port)).is_err() {
        assert_eq!(node.0.try_wait().unwrap(), None, "graph-node exited early");
        assert!(start.elapsed() < DEADLINE, "graph-node did not start");
        std::thread::sleep(Duration::from_millis(50));
    }

    let sent = Command::new("kill")
        .args(["-s", signal, &node.0.id().to_string()])
        .status()
        .unwrap();
    assert!(sent.success());

    let start = Instant::now();
    let status = loop {
        if let Some(status) = node.0.try_wait().unwrap() {
            break status;
        }
        assert!(start.elapsed() < DEADLINE, "graph-node ignored SIG{signal}");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(status.code(), Some(0), "after SIG{signal}: {status}");
}

#[test]
fn exits_cleanly_on_sigterm() {
    assert_exits_cleanly_on("TERM");
}

#[test]
fn exits_cleanly_on_sigint() {
    assert_exits_cleanly_on("INT");
}
