use super::*;

fn quiet() -> Wake {
    Arc::new(|| {})
}

fn wait(net: &Net) -> Event {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(e) = net.next() {
            return e;
        }
        assert!(Instant::now() < end, "nothing came");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn here(host: &Net) -> String {
    format!("127.0.0.1:{}", host.addr.port())
}

#[test]
fn a_code_is_read_as_people_type_it() {
    let code = new_code().unwrap();
    assert_eq!(code.len(), 11);
    assert_eq!(read_code(&code), Some(code.replace('-', "")));
    assert_eq!(read_code(" 7kq2m xr9to "), Some("7KQ2MXR9T0".into()));
    assert_eq!(read_code("7KQ2M"), None);
    assert_eq!(read_code("7KQ2M-XR9T\u{e9}"), None);
}

#[test]
fn messages_of_any_size_arrive_both_ways() {
    let code = new_code().unwrap();
    let host = Net::host(&code, "Ada", quiet()).unwrap();
    let guest = Net::join(&code, &here(&host), "Bo\n", quiet()).unwrap();
    assert!(matches!(wait(&guest), Event::Joined(0, n) if n == "Ada"));
    let Event::Joined(id, name) = wait(&host) else {
        panic!("not in");
    };
    assert_eq!(name, "Bo");
    for size in [1, CHUNK - 1, CHUNK, CHUNK + 1, 3 * CHUNK + 7] {
        let message: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        guest.send(None, message.clone());
        assert!(matches!(wait(&host), Event::Said(i, m) if i == id && m == message));
        host.send(Some(id), message.clone());
        assert!(matches!(wait(&guest), Event::Said(0, m) if m == message));
    }
    // What was sent last still arrives.
    guest.send(None, vec![9]);
    drop(guest);
    assert!(matches!(wait(&host), Event::Said(_, m) if m == [9]));
    assert!(matches!(wait(&host), Event::Left(i) if i == id));
}

#[test]
fn a_wrong_code_gets_nothing() {
    let host = Net::host("AAAAA-AAAAA", "Ada", quiet()).unwrap();
    let error = Net::join("AAAAA-AAAAB", &here(&host), "Eve", quiet()).err();
    assert_eq!(error.as_deref(), Some("The code is not right."));
    assert!(host.next().is_none());
    // Who does not speak the language is sent away, and the host goes on.
    let mut noise = TcpStream::connect(here(&host)).unwrap();
    noise.write_all(&[0xFF; 4096]).unwrap();
    assert!(Net::join("AAAAAAAAAA", &here(&host), "Bo", quiet()).is_ok());
}

#[test]
fn changed_repeated_or_cut_messages_are_refused() {
    let pair = || locks("AAAAAAAAAA", &[1; 16], &[2; 16]).unwrap().0;
    let mut wire = Vec::new();
    let mut lock = pair();
    send(&mut wire, &mut lock, b"one").unwrap();
    let first = wire.len();
    send(&mut wire, &mut lock, b"two").unwrap();
    let read = |bytes: &[u8], lock: &mut Lock| receive(&mut &bytes[..], lock, 100);
    let mut good = pair();
    assert_eq!(read(&wire[..first], &mut good).unwrap(), b"one");
    assert!(read(&wire[..first], &mut good).is_none(), "repeated");
    assert!(read(&wire[first..], &mut pair()).is_none(), "left out");
    for i in 0..first {
        let mut bad = wire[..first].to_vec();
        bad[i] ^= 1;
        assert!(read(&bad, &mut pair()).is_none(), "byte {i}");
    }
    assert!(read(&wire[..first - 1], &mut pair()).is_none(), "cut");
    // Too long for this moment.
    let mut long = Vec::new();
    send(&mut long, &mut pair(), &[0; 200]).unwrap();
    assert!(read(&long, &mut pair()).is_none());
}

#[test]
fn only_the_local_network_is_let_in() {
    for ip in [
        "192.168.1.4",
        "10.2.3.4",
        "127.0.0.1",
        "169.254.1.1",
        "fd00::1",
        "::1",
    ] {
        assert!(is_local(ip.parse().unwrap()), "{ip}");
    }
    for ip in ["8.8.8.8", "172.32.0.1", "2001:db8::1", "::ffff:8.8.8.8"] {
        assert!(!is_local(ip.parse().unwrap()), "{ip}");
    }
}
