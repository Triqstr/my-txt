//! Phone sync: gives the notes to the Ward's TXT app on your phone, over your own network.
//!
//! The phone asks and this computer answers. A phone can only ask for the list of pages
//! and for the text of a page; there is nothing it can ask for that changes a note.
//!
//! The two know each other by a connection code, made here and typed once on the phone.
//! The code itself never goes over the network. Everything after the first hello is
//! encrypted with keys made from it (AES-256-GCM), so without the code a device on the same
//! network can neither ask for notes nor read along.
//!
//! What goes over the network (the phone's side is in SyncClient.java; change both together):
//!
//! ```text
//! Finding the computer, UDP:
//!   phone, to everyone  "MYTXT-FIND-1\n" + 16 random bytes
//!   computer            "MYTXT-HERE-1\n" + proof that it knows the same code
//! Getting the notes, TCP:
//!   phone               "MYTXT-SYNC-1\n" + 16 random bytes
//!   computer            "MYTXT-SYNC-1\n" + 16 random bytes
//!   then, both ways     4 bytes length + that many encrypted bytes
//!   questions (JSON)    {"want":"list"}   {"want":"page","path":"Recipes/Soups.txt"}   {"want":"done","read":3}
//!   answers             0 + what was asked for, or 1 + what went wrong
//!   wrong code          the length FFFFFFFF, and nothing more
//! ```

use std::fs;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;

/// The port Ward's TXT listens on. The phone app has the same number.
pub const PORT: u16 = 27815;

const FIND: &[u8] = b"MYTXT-FIND-1\n";
const HERE: &[u8] = b"MYTXT-HERE-1\n";
const HELLO: &[u8] = b"MYTXT-SYNC-1\n";
const WRONG_CODE: u32 = u32::MAX;

/// Digits and letters that are hard to mix up: there is no I, L, O or U.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const CODE_LEN: usize = 16;

/// The longest question a phone can have, and the biggest page the phone app shows.
const MAX_QUESTION: usize = 64 * 1024;
const MAX_PAGE: u64 = 10 * 1024 * 1024;
const MAX_DEPTH: usize = 50;
/// How many phones can be busy at the same time, and how long to wait for a silent one.
const MAX_PHONES: usize = 8;
const PATIENCE: Duration = Duration::from_secs(15);

type Key = [u8; 32];

/// Makes a new connection code, such as `7K3M-Q2XD-9TPA-V4HC`.
pub fn new_code() -> io::Result<String> {
    let letters: Vec<u8> = random()?.iter().map(|b| LETTERS[(b % 32) as usize]).collect();
    Ok(letters.chunks(4).map(|c| String::from_utf8_lossy(c)).collect::<Vec<_>>().join("-"))
}

/// The code without dashes, spaces and typing slips, or `None` if it can't be one.
pub fn clean_code(typed: &str) -> Option<String> {
    let clean: String = typed
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| match c {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        })
        .collect();
    (clean.len() == CODE_LEN && clean.bytes().all(|b| LETTERS.contains(&b))).then_some(clean)
}

/// Where the code is kept: beside the settings file, but in a file only you can read.
pub fn code_path(settings: &Path) -> PathBuf {
    let hidden = settings.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
    settings.with_file_name(if hidden { ".phone-code" } else { "phone-code" })
}

/// The code this computer uses. The first time, one is made.
pub fn load_code(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Ok(text) if clean_code(&text).is_some() => Ok(text.trim().to_string()),
        Ok(_) => change_code(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => change_code(path),
        Err(e) => Err(e),
    }
}

/// Makes and keeps a new code. Phones with the old one can't connect any more.
pub fn change_code(path: &Path) -> io::Result<String> {
    let code = new_code()?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?.write_all(code.as_bytes())?;
    fs::rename(&tmp, path)?;
    Ok(code)
}

/// This computer's address on the network, to type on the phone if it can't find the computer.
pub fn own_address() -> Option<Ipv4Addr> {
    // Connecting a UDP socket sends nothing; it only looks up which address would be used.
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

/// True for addresses in a home network (or a private one such as Tailscale), not on the internet.
fn is_nearby(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_private() || ip.is_loopback() || ip.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(_) => false,
    }
}

fn random() -> io::Result<[u8; 16]> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(format!("no random numbers: {e}")))?;
    Ok(bytes)
}

fn hash(key: &[u8], parts: &[&[u8]]) -> Key {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("any length of key is fine");
    for part in parts {
        mac.update(part);
    }
    mac.finalize().into_bytes().into()
}

fn key_of(code: &str) -> io::Result<Key> {
    let clean = clean_code(code).ok_or_else(|| io::Error::other("the connection code is damaged"))?;
    // The old name stays here: phones already connected would lose their connection if it changed.
    Ok(hash(clean.as_bytes(), &[b"My TXT phone sync 1"]))
}

/// One direction of an encrypted connection. Each message has the next number, so one
/// that is changed, repeated or left out can't be read.
struct Lock {
    cipher: Aes256Gcm,
    count: u64,
}

impl Lock {
    fn new(key: Key) -> Lock {
        Lock { cipher: Aes256Gcm::new(&key.into()), count: 0 }
    }

    fn next(&mut self) -> Nonce<aes_gcm::aead::consts::U12> {
        let mut nonce = [0; 12];
        nonce[4..].copy_from_slice(&self.count.to_be_bytes());
        self.count += 1;
        nonce.into()
    }

    fn send(&mut self, to: &mut impl Write, message: &[u8]) -> io::Result<()> {
        let nonce = self.next();
        let locked = self.cipher.encrypt(&nonce, message).map_err(|_| io::Error::other("too long to send"))?;
        let mut out = Vec::with_capacity(locked.len() + 4);
        out.extend((locked.len() as u32).to_be_bytes());
        out.extend(locked);
        to.write_all(&out)
    }

    /// The next message. `InvalidData` means it was not made with the same code.
    fn receive(&mut self, from: &mut impl Read, longest: usize) -> io::Result<Vec<u8>> {
        let mut len = [0; 4];
        from.read_exact(&mut len)?;
        let len = u32::from_be_bytes(len) as usize;
        if len > longest + 16 {
            return Err(io::Error::other("the message is too long"));
        }
        let mut locked = vec![0; len];
        from.read_exact(&mut locked)?;
        let nonce = self.next();
        self.cipher.decrypt(&nonce, locked.as_slice()).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
    }
}

/// The two directions: what the phone sends, and what the computer sends.
fn locks(key: &Key, phone: &[u8], computer: &[u8]) -> (Lock, Lock) {
    (
        Lock::new(hash(key, &[b"to computer", phone, computer])),
        Lock::new(hash(key, &[b"to phone", phone, computer])),
    )
}

/// A phone has all the notes now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Synced {
    /// How many pages were new or changed since the phone's last time.
    pub read: usize,
}

struct Shared {
    root: PathBuf,
    key: Key,
    stop: AtomicBool,
    busy: AtomicUsize,
    told: Box<dyn Fn(Synced) + Send + Sync>,
}

/// Phone sync while it is on. It stops when this is dropped.
pub struct Server {
    shared: Arc<Shared>,
    port: u16,
    threads: Vec<JoinHandle<()>>,
}

impl Server {
    /// Starts answering phones that have `code`. `told` is called, on another thread, each
    /// time a phone has got the notes.
    pub fn start(
        root: &Path,
        code: &str,
        port: u16,
        told: impl Fn(Synced) + Send + Sync + 'static,
    ) -> io::Result<Server> {
        let shared = Arc::new(Shared {
            root: root.to_path_buf(),
            key: key_of(code)?,
            stop: AtomicBool::new(false),
            busy: AtomicUsize::new(0),
            told: Box::new(told),
        });
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?;
        let port = listener.local_addr()?.port();
        let finder = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
        let (a, b) = (shared.clone(), shared.clone());
        let threads =
            vec![std::thread::spawn(move || answer_finders(&a, &finder)), std::thread::spawn(move || accept(&b, &listener))];
        Ok(Server { shared, port, threads })
    }

    #[cfg(test)]
    fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // Both threads are waiting for a phone. Knock, so they see that it is time to stop.
        let me = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let knocked = TcpStream::connect_timeout(&me, Duration::from_secs(1)).is_ok()
            && UdpSocket::bind("127.0.0.1:0").and_then(|s| s.send_to(b"stop", me)).is_ok();
        if knocked {
            for t in self.threads.drain(..) {
                let _ = t.join();
            }
        }
    }
}

/// Tells phones that call out where this computer is.
fn answer_finders(shared: &Shared, socket: &UdpSocket) {
    let mut buffer = [0; 64];
    while !shared.stop.load(Ordering::SeqCst) {
        let Ok((len, from)) = socket.recv_from(&mut buffer) else {
            std::thread::sleep(Duration::from_millis(200)); // never spin on an error that stays
            continue;
        };
        if let Some(number) = buffer[..len].strip_prefix(FIND).filter(|n| n.len() == 16 && is_nearby(from.ip())) {
            let _ = socket.send_to(&[HERE, &hash(&shared.key, &[b"find", number])].concat(), from);
        }
    }
}

fn accept(shared: &Arc<Shared>, listener: &TcpListener) {
    loop {
        let phone = listener.accept();
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok((stream, from)) = phone else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        if !is_nearby(from.ip()) || shared.busy.load(Ordering::SeqCst) >= MAX_PHONES {
            continue;
        }
        shared.busy.fetch_add(1, Ordering::SeqCst);
        let shared = shared.clone();
        std::thread::spawn(move || {
            let _ = serve(&shared, stream); // a phone that goes away is nothing to tell about
            shared.busy.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

/// Answers one phone until it is done.
fn serve(shared: &Shared, mut stream: TcpStream) -> io::Result<()> {
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    stream.set_nodelay(true)?;
    let mut hello = [0; HELLO.len() + 16];
    stream.read_exact(&mut hello)?;
    let Some(phone) = hello.strip_prefix(HELLO) else { return Ok(()) };
    let own = random()?;
    stream.write_all(&[HELLO, &own].concat())?;
    let (mut from_phone, mut to_phone) = locks(&shared.key, phone, &own);

    let mut listed = std::collections::HashSet::new();
    loop {
        let question = match from_phone.receive(&mut stream, MAX_QUESTION) {
            Ok(q) => q,
            Err(e) if e.kind() == io::ErrorKind::InvalidData => return stream.write_all(&WRONG_CODE.to_be_bytes()),
            Err(e) => return Err(e),
        };
        if shared.stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        let question: Value = serde_json::from_slice(&question)?;
        let answer = match question["want"].as_str() {
            Some("list") => list(&shared.root).map(|entries| {
                listed = entries.iter().filter_map(|e| e["path"].as_str().map(str::to_string)).collect();
                json!({ "computer": computer_name(), "entries": entries }).to_string().into_bytes()
            }),
            // Only what was in the list can be asked for, so nothing outside the notes folder.
            Some("page") => match question["path"].as_str().filter(|p| listed.contains(*p)) {
                Some(path) => read_page(&shared.root.join(path)),
                None => Err(io::Error::other("There is no such page.")),
            },
            Some("done") => {
                (shared.told)(Synced { read: question["read"].as_u64().unwrap_or(0) as usize });
                Ok(Vec::new())
            }
            _ => Err(io::Error::other("Ward's TXT on the computer is older than the app on the phone. Update it.")),
        };
        let message = match answer {
            Ok(bytes) => [&[0], bytes.as_slice()].concat(),
            Err(e) => [&[1], e.to_string().as_bytes()].concat(),
        };
        to_phone.send(&mut stream, &message)?;
    }
}

fn computer_name() -> String {
    fs::read_to_string("/proc/sys/kernel/hostname").map(|n| n.trim().to_string()).unwrap_or_default()
}

fn read_page(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(MAX_PAGE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PAGE {
        return Err(io::Error::other("This file is too big to show on the phone."));
    }
    Ok(bytes)
}

/// Every page file and folder in the notes folder, by the same rules as the page list.
fn list(root: &Path) -> io::Result<Vec<Value>> {
    let mut out = Vec::new();
    walk(root, "", 0, &mut out)?;
    Ok(out)
}

fn walk(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<Value>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else { continue };
        if name.starts_with('.') {
            continue;
        }
        // Follows links, as the page list does. A file that has just gone is left out.
        let Ok(meta) = fs::metadata(entry.path()) else { continue };
        let path = format!("{prefix}{name}");
        if meta.is_dir() {
            out.push(json!({ "path": path, "folder": true }));
            if depth < MAX_DEPTH {
                walk(&entry.path(), &format!("{path}/"), depth + 1, out)?;
            }
        } else if meta.is_file() && name.ends_with(".txt") {
            // The time the file was last touched in any way. Unlike the time of the last
            // change to its text, this also moves on when an older file is put in its place.
            let touched = meta.ctime() * 1000 + meta.ctime_nsec() / 1_000_000;
            out.push(json!({ "path": path, "modified": touched, "size": meta.len() }));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const CODE: &str = "7K3M-Q2XD-9TPA-V4HC";

    /// A phone, as far as the network can tell.
    struct Phone {
        stream: TcpStream,
        send: Lock,
        receive: Lock,
    }

    impl Phone {
        fn connect(server: &Server, code: &str) -> Phone {
            let mut stream = TcpStream::connect(("127.0.0.1", server.port())).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let own = random().unwrap();
            stream.write_all(&[HELLO, &own].concat()).unwrap();
            let mut hello = [0; HELLO.len() + 16];
            stream.read_exact(&mut hello).unwrap();
            let (send, receive) = locks(&key_of(code).unwrap(), &own, hello.strip_prefix(HELLO).unwrap());
            Phone { stream, send, receive }
        }

        fn ask(&mut self, question: Value) -> Result<Vec<u8>, String> {
            self.send.send(&mut self.stream, question.to_string().as_bytes()).unwrap();
            let answer = self.receive.receive(&mut self.stream, 100 << 20).unwrap();
            match answer[0] {
                0 => Ok(answer[1..].to_vec()),
                _ => Err(String::from_utf8_lossy(&answer[1..]).into_owned()),
            }
        }

        fn list(&mut self) -> Vec<(String, i64)> {
            let answer: Value = serde_json::from_slice(&self.ask(json!({"want": "list"})).unwrap()).unwrap();
            let mut all: Vec<_> = answer["entries"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| (e["path"].as_str().unwrap().to_string(), e["modified"].as_i64().unwrap_or(0)))
                .collect();
            all.sort();
            all
        }
    }

    fn notes() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Recipes/Soups")).unwrap();
        fs::create_dir_all(dir.path().join(".trash")).unwrap();
        fs::write(dir.path().join("Home.txt"), "Hello é😀").unwrap();
        fs::write(dir.path().join("Recipes/Soups/Tomato.txt"), "soup").unwrap();
        fs::write(dir.path().join(".trash/Old.txt"), "old").unwrap();
        fs::write(dir.path().join(".phone-code"), CODE).unwrap();
        fs::write(dir.path().join("photo.jpg"), "x").unwrap();
        dir
    }

    fn names(list: Vec<(String, i64)>) -> Vec<String> {
        list.into_iter().map(|(name, _)| name).collect()
    }

    #[test]
    fn a_phone_with_the_code_gets_the_pages() {
        let dir = notes();
        let told = Arc::new(Mutex::new(Vec::new()));
        let t = told.clone();
        let server = Server::start(dir.path(), CODE, 0, move |s| t.lock().unwrap().push(s)).unwrap();
        // Typed with small letters, and without the dashes.
        let mut phone = Phone::connect(&server, "7k3mq2xd9tpav4hc");
        assert_eq!(names(phone.list()), ["Home.txt", "Recipes", "Recipes/Soups", "Recipes/Soups/Tomato.txt"]);
        assert_eq!(phone.ask(json!({"want": "page", "path": "Home.txt"})).unwrap(), "Hello é😀".as_bytes());
        phone.ask(json!({"want": "done", "read": 2})).unwrap();
        assert_eq!(*told.lock().unwrap(), [Synced { read: 2 }]);
    }

    #[test]
    fn a_wrong_code_gets_nothing() {
        let dir = notes();
        let server = Server::start(dir.path(), CODE, 0, |_| {}).unwrap();
        let mut phone = Phone::connect(&server, "7K3M-Q2XD-9TPA-V4HD");
        phone.send.send(&mut phone.stream, br#"{"want":"list"}"#).unwrap();
        let mut rest = Vec::new();
        phone.stream.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, WRONG_CODE.to_be_bytes());
    }

    #[test]
    fn a_repeated_message_is_refused() {
        let dir = notes();
        let server = Server::start(dir.path(), CODE, 0, |_| {}).unwrap();
        let mut phone = Phone::connect(&server, CODE);
        phone.list();
        phone.send.count = 0;
        phone.send.send(&mut phone.stream, br#"{"want":"list"}"#).unwrap();
        let mut rest = Vec::new();
        phone.stream.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, WRONG_CODE.to_be_bytes());
    }

    #[test]
    fn nothing_outside_the_page_list_can_be_read() {
        let dir = notes();
        let server = Server::start(dir.path(), CODE, 0, |_| {}).unwrap();
        let mut phone = Phone::connect(&server, CODE);
        let page = |path: &str| json!({"want": "page", "path": path});
        assert!(phone.ask(page("Home.txt")).is_err(), "not before the list was asked for");
        phone.list();
        for path in [".trash/Old.txt", ".phone-code", "../secret.txt", "/etc/passwd", "photo.jpg", "Recipes/../Home.txt"] {
            assert_eq!(phone.ask(page(path)), Err("There is no such page.".into()), "{path}");
        }
        assert!(phone.ask(json!({"want": "write", "path": "Home.txt"})).is_err());
        assert_eq!(fs::read_to_string(dir.path().join("Home.txt")).unwrap(), "Hello é😀");
    }

    #[test]
    fn renamed_deleted_and_replaced_pages_show_in_the_list() {
        let dir = notes();
        let server = Server::start(dir.path(), CODE, 0, |_| {}).unwrap();
        let mut phone = Phone::connect(&server, CODE);
        let before = phone.list();
        std::thread::sleep(Duration::from_millis(20));
        fs::remove_dir_all(dir.path().join("Recipes")).unwrap();
        // The same size and the same time of change, but another text.
        let home = dir.path().join("Home.txt");
        let time = fs::metadata(&home).unwrap().modified().unwrap();
        fs::write(dir.path().join("new"), "Jello é😀").unwrap();
        fs::File::options().write(true).open(dir.path().join("new")).unwrap().set_modified(time).unwrap();
        fs::rename(dir.path().join("new"), &home).unwrap();
        let after = phone.list();
        assert_eq!(names(after.clone()), ["Home.txt"]);
        assert_ne!(after[0].1, before[0].1);
    }

    #[test]
    fn the_computer_can_be_found_and_proves_it_has_the_code() {
        let dir = notes();
        let server = Server::start(dir.path(), CODE, 0, |_| {}).unwrap();
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let number = random().unwrap();
        socket.send_to(b"something else", ("127.0.0.1", server.port())).unwrap();
        socket.send_to(&[FIND, &number].concat(), ("127.0.0.1", server.port())).unwrap();
        let mut buffer = [0; 100];
        let len = socket.recv(&mut buffer).unwrap();
        let proof = hash(&key_of(CODE).unwrap(), &[b"find", &number]);
        assert_eq!(buffer[..len], [HERE, &proof].concat());
    }

    #[test]
    fn switching_off_frees_the_port_and_cuts_off_phones() {
        let dir = notes();
        let server = Server::start(dir.path(), CODE, 0, |_| {}).unwrap();
        let port = server.port();
        let mut phone = Phone::connect(&server, CODE);
        phone.list();
        drop(server);
        phone.send.send(&mut phone.stream, br#"{"want":"list"}"#).unwrap();
        let mut rest = Vec::new();
        let _ = phone.stream.read_to_end(&mut rest);
        assert!(rest.is_empty());
        Server::start(dir.path(), "0000-0000-0000-0000", port, |_| {}).unwrap();
    }

    #[test]
    fn codes_are_kept_private_and_survive_typing_slips() {
        let dir = tempfile::tempdir().unwrap();
        let path = code_path(&dir.path().join("sub/settings.conf"));
        let code = load_code(&path).unwrap();
        assert_eq!(code.len(), 19);
        assert_eq!(load_code(&path).unwrap(), code, "the same code the next time");
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        assert_ne!(change_code(&path).unwrap(), code);
        assert_eq!(clean_code(" oIl2 3456 789a bcde ").as_deref(), Some("01123456789ABCDE"));
        assert_eq!(clean_code("too short"), None);
        assert_eq!(code_path(Path::new("/t/.settings.conf")), Path::new("/t/.phone-code"));
    }

    #[test]
    fn only_addresses_near_by_are_served() {
        for ip in ["192.168.1.20", "10.0.0.5", "172.20.1.1", "169.254.3.4", "127.0.0.1", "100.100.1.1"] {
            assert!(is_nearby(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "100.128.0.1", "2001:db8::1"] {
            assert!(!is_nearby(ip.parse().unwrap()), "{ip}");
        }
    }

    /// Not a test by itself: android/test.sh runs it, so the phone's code has a computer to talk to.
    #[test]
    #[ignore]
    fn serve_the_phone_test() {
        let Some(dir) = std::env::var_os("MYTXT_TEST_SYNC").map(PathBuf::from) else { return };
        let _server = Server::start(&dir, CODE, 27816, |s| println!("synced, {} read", s.read)).unwrap();
        fs::write(dir.join(".ready"), "").unwrap();
        for _ in 0..600 {
            if dir.join(".stop").exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// SyncClientTest.java, the phone's own test, has the same numbers.
    #[test]
    fn the_keys_are_the_ones_the_phone_makes() {
        let hex = |k: Key| k.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(key_of(CODE).unwrap()), "7122c41b2ddc4d1553bbb35de2e824eedccec54ac8e86760183128ef56285c52");
    }
}
