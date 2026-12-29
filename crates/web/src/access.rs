//! PIN và phiên đăng nhập (mục 15.7 của đặc tả).
//!
//! PIN chỉ lưu dạng băm Argon2id. Phiên của máy tính bảng là một mã có ký tên, nên mở lại app
//! thì không phải nhập PIN lại, và đổi PIN thì mọi máy phải đăng nhập lại.

use std::{
    collections::HashMap,
    fs, io,
    net::IpAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use hmac::{Hmac, KeyInit, Mac};
use plan_store::write_atomic;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use tokio::sync::Semaphore;

const PIN_LENGTH: std::ops::RangeInclusive<usize> = 4..=8;
/// Sai chừng này lần thì khóa. Từ lần khóa thứ hai, thời gian khóa tăng gấp đôi.
const MAX_WRONG: u32 = 5;
const LOCK: Duration = Duration::from_secs(30);
const LONGEST_LOCK: Duration = Duration::from_secs(15 * 60);
/// Tính trên mọi máy cộng lại, để dò PIN từ nhiều địa chỉ cũng không nhanh hơn.
const MAX_WRONG_ALL: u32 = 30;
const SESSION: Duration = Duration::from_secs(30 * 24 * 3600);

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    pin: Option<String>,
    /// Khóa ký phiên đăng nhập, đổi mỗi lần đổi PIN.
    secret: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denied {
    /// Chưa đặt PIN thì không ai vào được.
    NoPin,
    Wrong {
        left: u32,
    },
    Locked {
        seconds: u64,
    },
}

#[derive(Default)]
struct Attempts {
    wrong: u32,
    locks: u32,
    until: Option<Instant>,
}

impl Attempts {
    fn locked(&self, now: Instant) -> Option<Denied> {
        let left = self.until?.checked_duration_since(now)?;
        (!left.is_zero()).then(|| Denied::Locked {
            seconds: left.as_secs() + 1,
        })
    }

    /// Tính trước một lần sai, để nhiều yêu cầu cùng lúc không lách được giới hạn.
    fn reserve(&mut self, now: Instant, most: u32) {
        self.wrong += 1;
        if self.wrong >= most {
            self.wrong = 0;
            self.locks += 1;
            let times = 1 << (self.locks - 1).min(10);
            self.until = Some(now + (LOCK * times).min(LONGEST_LOCK));
        }
    }
}

struct State {
    stored: Stored,
    /// Mã nhanh của PIN vừa kiểm đúng, chỉ nằm trong RAM. Companion gửi PIN theo từng yêu cầu,
    /// không thể băm Argon2 lại mỗi lần.
    known: Option<Vec<u8>>,
    addresses: HashMap<IpAddr, Attempts>,
    all: Attempts,
}

pub struct Access {
    path: PathBuf,
    state: Mutex<State>,
    /// Khóa riêng của lần chạy này, để tính mã nhanh.
    key: [u8; 32],
    /// Băm Argon2 tốn 19 MB và nhiều CPU. Mỗi lúc chỉ một, để người lạ không làm nghẽn máy.
    hashing: Semaphore,
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("Windows luôn có nguồn ngẫu nhiên");
    bytes
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let pairs = text.as_bytes().chunks(2);
    pairs
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

fn signer(key: &[u8], text: &str) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC nhận khóa dài bất kỳ");
    mac.update(text.as_bytes());
    mac
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Access {
    pub fn open(folder: &Path) -> Self {
        let path = folder.join("web-access.json");
        let stored = fs::read_to_string(&path).ok();
        let stored = stored.and_then(|text| serde_json::from_str(&text).ok());
        Self {
            path,
            state: Mutex::new(State {
                stored: stored.unwrap_or_default(),
                known: None,
                addresses: HashMap::new(),
                all: Attempts::default(),
            }),
            key: random(),
            hashing: Semaphore::new(1),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    pub fn has_pin(&self) -> bool {
        self.state().stored.pin.is_some()
    }

    pub fn valid_pin(pin: &str) -> bool {
        PIN_LENGTH.contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
    }

    /// Đổi PIN. Mọi máy đã đăng nhập phải nhập lại. Tốn khoảng một phần mười giây.
    pub fn set_pin(&self, pin: &str) -> io::Result<()> {
        if !Self::valid_pin(pin) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let hash = Argon2::default().hash_password(pin.as_bytes());
        let hash = hash.map_err(|_| io::Error::other("không băm được PIN"))?;
        let stored = Stored {
            pin: Some(hash.to_string()),
            secret: hex(&random::<32>()),
        };
        let text = serde_json::to_string_pretty(&stored).map_err(io::Error::other)?;
        write_atomic(&self.path, text.as_bytes())?;
        let mut state = self.state();
        state.stored = stored;
        state.known = None;
        state.addresses.clear();
        state.all = Attempts::default();
        Ok(())
    }

    /// So PIN mà không tính vào số lần sai. Chỉ dành cho người đang ngồi ở app.
    pub fn is_pin(&self, pin: &str) -> bool {
        let hash = self.state().stored.pin.clone();
        let matches = |hash: &str| {
            PasswordHash::new(hash).is_ok_and(|hash| {
                Argon2::default()
                    .verify_password(pin.as_bytes(), &hash)
                    .is_ok()
            })
        };
        Self::valid_pin(pin) && hash.is_some_and(|hash| matches(&hash))
    }

    /// Trả lời ngay được thì trả lời: đang bị khóa, hoặc đúng PIN vừa kiểm xong.
    fn quick_answer(&self, quick: &Hmac<Sha256>, from: IpAddr) -> Result<Option<String>, Denied> {
        let state = self.state();
        let now = Instant::now();
        let hash = state.stored.pin.clone().ok_or(Denied::NoPin)?;
        let own = state.addresses.get(&from);
        if let Some(denied) = own.and_then(|a| a.locked(now)).or(state.all.locked(now)) {
            return Err(denied);
        }
        let known = state.known.as_deref();
        let same = known.is_some_and(|known| quick.clone().verify_slice(known).is_ok());
        Ok((!same).then_some(hash))
    }

    pub async fn check_pin(self: &Arc<Self>, pin: &str, from: IpAddr) -> Result<(), Denied> {
        let quick = signer(&self.key, pin);
        if self.quick_answer(&quick, from)?.is_none() {
            return Ok(());
        }
        // Lần lượt từng người. Companion vừa nối là hỏi cả chục ảnh cùng lúc với cùng một PIN đúng:
        // người đầu kiểm xong thì những người sau được trả lời ngay, không bị tính là đang dò.
        let _turn = self.hashing.acquire().await.expect("không bao giờ đóng");
        let Some(hash) = self.quick_answer(&quick, from)? else {
            return Ok(());
        };
        {
            let mut state = self.state();
            let now = Instant::now();
            // Người lạ đổi địa chỉ liên tục cũng không làm danh sách này phình mãi.
            if state.addresses.len() > 1000 {
                state.addresses.retain(|_, a| a.locked(now).is_some());
            }
            state.all.reserve(now, MAX_WRONG_ALL);
            state
                .addresses
                .entry(from)
                .or_default()
                .reserve(now, MAX_WRONG);
        }
        // Quá dài thì chắc chắn sai, khỏi băm.
        let right = Self::valid_pin(pin) && {
            let pin = pin.to_owned();
            let checked = hash.clone();
            let check = tokio::task::spawn_blocking(move || {
                PasswordHash::new(&checked).is_ok_and(|hash| {
                    let argon = Argon2::default();
                    argon.verify_password(pin.as_bytes(), &hash).is_ok()
                })
            });
            check.await.unwrap_or(false)
        };
        let mut state = self.state();
        if right && state.stored.pin.as_ref() == Some(&hash) {
            state.known = Some(quick.finalize().into_bytes().to_vec());
            state.addresses.remove(&from);
            state.all = Attempts::default();
            return Ok(());
        }
        let attempts = state.addresses.entry(from).or_default();
        Err(attempts.locked(Instant::now()).unwrap_or(Denied::Wrong {
            left: MAX_WRONG - attempts.wrong,
        }))
    }

    /// Mã phiên cho máy vừa nhập đúng PIN: hạn dùng, một số ngẫu nhiên và chữ ký.
    pub fn new_session(&self) -> (String, Duration) {
        let expires = unix_now() + SESSION.as_secs();
        let body = format!("{expires}.{}", hex(&random::<16>()));
        let mac = signer(self.state().stored.secret.as_bytes(), &body);
        let mac = hex(&mac.finalize().into_bytes());
        (format!("{body}.{mac}"), SESSION)
    }

    pub fn session_ok(&self, token: &str) -> bool {
        let state = self.state();
        // Chưa đặt PIN thì khóa ký rỗng, ai cũng ký được.
        if state.stored.pin.is_none() || state.stored.secret.is_empty() {
            return false;
        }
        let Some((body, mac)) = token.rsplit_once('.') else {
            return false;
        };
        let signed = unhex(mac).is_some_and(|mac| {
            let signer = signer(state.stored.secret.as_bytes(), body);
            signer.verify_slice(&mac).is_ok()
        });
        let expires = body.split('.').next().and_then(|e| e.parse::<u64>().ok());
        signed && expires.is_some_and(|expires| expires > unix_now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 1, 7));
    const OTHER: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 1, 8));

    #[tokio::test]
    async fn the_pin_is_never_written_down() {
        let dir = tempfile::tempdir().unwrap();
        let access = Arc::new(Access::open(dir.path()));
        assert_eq!(access.check_pin("1234", HOME).await, Err(Denied::NoPin));
        assert!(!access.session_ok("99999999999.00.00"));
        for bad in ["", "123", "123456789", "12a4", "１２３４"] {
            assert!(access.set_pin(bad).is_err(), "{bad}");
        }
        access.set_pin("482913").unwrap();
        let text = fs::read_to_string(dir.path().join("web-access.json")).unwrap();
        assert!(
            text.contains("$argon2id$") && !text.contains("482913"),
            "{text}"
        );
        assert_eq!(access.check_pin("482913", HOME).await, Ok(()));
        let (token, _) = access.new_session();
        assert!(access.session_ok(&token));

        // Mở lại app thì PIN và phiên vẫn còn dùng được.
        let again = Arc::new(Access::open(dir.path()));
        assert!(again.has_pin() && again.session_ok(&token));
        assert_eq!(again.check_pin("482913", HOME).await, Ok(()));
        // Sửa mã phiên thì không vào được.
        let longer = token.replacen(|c: char| c.is_ascii_digit(), "9", 1);
        assert!(longer == token || !again.session_ok(&longer));
        let (body, _) = token.rsplit_once('.').unwrap();
        assert!(!again.session_ok(body) && !again.session_ok(&format!("{body}.")));
        // Đổi PIN thì mọi phiên cũ hết hiệu lực.
        again.set_pin("0000").unwrap();
        assert!(!again.session_ok(&token));
        assert!(again.check_pin("482913", HOME).await.is_err());
    }

    #[tokio::test]
    async fn wrong_pins_lock_the_address() {
        let dir = tempfile::tempdir().unwrap();
        let access = Arc::new(Access::open(dir.path()));
        access.set_pin("4829").unwrap();
        for left in (1..MAX_WRONG).rev() {
            let denied = access.check_pin("0000", HOME).await;
            assert_eq!(denied, Err(Denied::Wrong { left }));
        }
        let locked = access.check_pin("0000", HOME).await;
        assert!(
            matches!(locked, Err(Denied::Locked { seconds: 29..=31 })),
            "{locked:?}"
        );
        // Đang khóa thì PIN đúng cũng không vào, để không lộ là đã dò trúng.
        assert!(matches!(
            access.check_pin("4829", HOME).await,
            Err(Denied::Locked { .. })
        ));
        // Máy khác không bị vạ lây.
        assert_eq!(access.check_pin("4829", OTHER).await, Ok(()));

        // Hết khóa mà sai tiếp thì khóa lâu gấp đôi.
        access.state().addresses.get_mut(&HOME).unwrap().until = Some(Instant::now());
        for _ in 0..MAX_WRONG {
            let _ = access.check_pin("1111", HOME).await;
        }
        let denied = access.check_pin("4829", HOME).await;
        assert!(
            matches!(denied, Err(Denied::Locked { seconds: 58..=61 })),
            "{denied:?}"
        );
    }

    #[tokio::test]
    async fn guessing_from_many_addresses_is_no_faster() {
        let dir = tempfile::tempdir().unwrap();
        let access = Arc::new(Access::open(dir.path()));
        access.set_pin("4829").unwrap();
        // PIN quá dài thì không tốn công băm, nhưng vẫn tính là sai.
        for n in 0..MAX_WRONG_ALL {
            let from = IpAddr::from([10, 0, 0, n as u8]);
            let denied = access.check_pin("không phải số", from).await;
            assert!(
                matches!(denied, Err(Denied::Wrong { .. })),
                "{n} {denied:?}"
            );
        }
        let denied = access.check_pin("4829", OTHER).await;
        assert!(matches!(denied, Err(Denied::Locked { .. })));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn many_first_requests_with_the_right_pin_are_not_a_guess() {
        let dir = tempfile::tempdir().unwrap();
        let access = Arc::new(Access::open(dir.path()));
        access.set_pin("4829").unwrap();
        let asks = (0..40).map(|_| {
            let access = access.clone();
            tokio::spawn(async move { access.check_pin("4829", HOME).await })
        });
        for ask in asks.collect::<Vec<_>>() {
            assert_eq!(ask.await.unwrap(), Ok(()));
        }
    }

    #[tokio::test]
    async fn parallel_guesses_do_not_slip_through() {
        let dir = tempfile::tempdir().unwrap();
        let access = Arc::new(Access::open(dir.path()));
        access.set_pin("4829").unwrap();
        let guesses = (0..20).map(|n| {
            let access = access.clone();
            tokio::spawn(async move { access.check_pin(&format!("{n:04}"), HOME).await })
        });
        let mut wrong = 0;
        for guess in guesses.collect::<Vec<_>>() {
            wrong += u32::from(matches!(guess.await.unwrap(), Err(Denied::Wrong { .. })));
        }
        assert!(wrong < MAX_WRONG, "{wrong} lần được kiểm trước khi khóa");
        let denied = access.check_pin("4829", HOME).await;
        assert!(matches!(denied, Err(Denied::Locked { .. })));
    }
}
