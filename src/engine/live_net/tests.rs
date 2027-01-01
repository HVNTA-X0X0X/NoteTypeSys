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

/// A connection that this side leads by hand.
fn by_hand(host: &Net, hello: &[u8; 24]) -> (TcpStream, [u8; 24]) {
    let mut s = TcpStream::connect(here(host)).unwrap();
    s.set_read_timeout(Some(PATIENCE * 2)).unwrap();
    s.write_all(hello).unwrap();
    let mut theirs = [0u8; 24];
    s.read_exact(&mut theirs).unwrap();
    (s, theirs)
}

fn hello(magic: &[u8; 8]) -> [u8; 24] {
    let mut h = [7u8; 24];
    h[..8].copy_from_slice(magic);
    h
}

#[test]
fn an_older_version_is_told_apart_from_a_wrong_code() {
    // A newer guest with an older host.
    let old = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = old.local_addr().unwrap().to_string();
    let host = std::thread::spawn(move || {
        let (mut s, _) = old.accept().unwrap();
        s.write_all(&hello(b"NTSLIVE1")).unwrap();
        let mut theirs = [0u8; 24];
        s.read_exact(&mut theirs).unwrap();
        // Nothing that comes from the code is sent to an older version.
        let mut rest = Vec::new();
        s.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty());
    });
    let error = Net::join("AAAAA-AAAAA", &at, "Bo", quiet()).err();
    assert_eq!(error.as_deref(), Some(OTHER_VERSION));
    host.join().unwrap();
    // Older guests with a newer host, which says so once.
    let host = Net::host("AAAAA-AAAAA", "Ada", quiet()).unwrap();
    for _ in 0..2 {
        let (mut s, _) = by_hand(&host, &hello(b"NTSLIVE1"));
        let mut rest = Vec::new();
        s.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty());
    }
    let _guest = Net::join("AAAAA-AAAAA", &here(&host), "Bo", quiet()).unwrap();
    assert!(matches!(wait(&host), Event::OtherVersion));
    assert!(matches!(wait(&host), Event::Joined(1, _)));
}

/// Both proofs, as each side works them out from what reached it.
fn proofs(guest: &str, host: &str, spoil: impl Fn(&mut Vec<u8>, &mut Vec<u8>)) -> Option<bool> {
    let (g, mut to_host) = begin(guest, false);
    let (h, mut to_guest) = begin(host, true);
    spoil(&mut to_host, &mut to_guest);
    let (a, b) = (hello(MAGIC), [9; 24]);
    let g = agree(g, &to_guest, &a, &b)?;
    let h = agree(h, &to_host, &a, &b)?;
    assert_ne!(g.guest_proof, g.host_proof);
    assert_eq!(g.guest_proof == h.guest_proof, g.host_proof == h.host_proof);
    Some(same(&g.guest_proof, &h.guest_proof))
}

#[test]
fn only_the_same_code_and_untouched_shares_agree() {
    assert_eq!(proofs("AAAAAAAAAA", "AAAAAAAAAA", |_, _| ()), Some(true));
    assert_eq!(proofs("AAAAAAAAAA", "AAAAAAAAAB", |_, _| ()), Some(false));
    for byte in 0..SHARE {
        for host in [true, false] {
            let spoil = |a: &mut Vec<u8>, b: &mut Vec<u8>| (if host { a } else { b })[byte] ^= 1;
            assert_ne!(proofs("AAAAAAAAAA", "AAAAAAAAAA", spoil), Some(true));
        }
    }
    // Sent back to where it came from.
    let back = proofs("AAAAAAAAAA", "AAAAAAAAAA", |a, b| *b = a.clone());
    assert_eq!(back, None);
    // The first bytes of both sides count as well.
    let (g, to_host) = begin("AAAAAAAAAA", false);
    let (h, to_guest) = begin("AAAAAAAAAA", true);
    let g = agree(g, &to_guest, &[1; 24], &[2; 24]).unwrap();
    let h = agree(h, &to_host, &[1; 24], &[3; 24]).unwrap();
    assert!(!same(&g.guest_proof, &h.guest_proof));
}

#[test]
fn a_recorded_guest_cannot_be_played_again() {
    let code = "AAAAAAAAAA";
    let host = Net::host(code, "Ada", quiet()).unwrap();
    let mine = hello(MAGIC);
    let (mut s, theirs) = by_hand(&host, &mine);
    let (half, share) = begin(code, false);
    s.write_all(&share).unwrap();
    let mut their_share = [0u8; SHARE];
    s.read_exact(&mut their_share).unwrap();
    let mut k = agree(half, &their_share, &mine, &theirs).unwrap();
    let mut said = k.guest_proof.to_vec();
    send(&mut said, &mut k.to_host, b"Bo").unwrap();
    s.write_all(&said).unwrap();
    assert!(matches!(wait(&host), Event::Joined(1, n) if n == "Bo"));
    // The same bytes once more: the host has new numbers, so they prove nothing, and it sends
    // nothing after its share.
    let (mut again, _) = by_hand(&host, &mine);
    again.write_all(&[share, said].concat()).unwrap();
    again.read_exact(&mut their_share).unwrap();
    let mut rest = Vec::new();
    // Windows may report the closed connection as an error.
    let _ = again.read_to_end(&mut rest);
    assert!(rest.is_empty());
    drop(s);
    assert!(matches!(wait(&host), Event::Left(1)));
    assert!(host.next().is_none());
}

#[test]
fn after_three_wrong_codes_the_right_one_has_to_wait() {
    let host = Net::host("AAAAA-AAAAA", "Ada", quiet()).unwrap();
    for _ in 0..3 {
        assert!(Net::join("AAAAA-AAAAB", &here(&host), "Eve", quiet()).is_err());
    }
    assert!(Net::join("AAAAA-AAAAA", &here(&host), "Eve", quiet()).is_err());
    assert!(host.next().is_none());
}

#[test]
fn changed_repeated_or_cut_messages_are_refused() {
    let pair = || Lock::new(&[1; 32], b"to host");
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
