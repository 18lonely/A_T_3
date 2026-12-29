//! Đường tới một camera: VISCA qua ba kiểu truyền, hoặc hàm PTZ của vMix.

use std::{
    collections::VecDeque,
    future::pending,
    time::{Duration, Instant},
};

use domain::InputRef;
use outbound::{Exit, Fault, Tcp, Udp};
use ptz::{Command, FrameKind, Reply, Splitter, ViscaError, read_sony, reset, wrap_sony};
use tokio::sync::mpsc;
use vmix::{Call, CommandClient, Sent};

use super::setup::{CameraLink, ViscaWire};
use crate::{
    Gate, Outcome,
    commands::{blocked, describe},
};

/// Chờ một camera VISCA trả lời.
pub(super) const ANSWER: Duration = Duration::from_millis(1000);
/// Chờ mở kết nối TCP, và chờ ghi xong một gói.
const CONNECT: Duration = Duration::from_millis(1000);

/// Việc camera phải làm. Lưu và gọi preset khác nhau giữa VISCA và vMix.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Job {
    Visca(Command),
    Vmix(Call),
}

/// Lý do một lệnh không xong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Failure {
    /// Camera đang bận, lệnh bị bỏ. Gửi lại được.
    Busy,
    /// Camera nhận nhưng không làm.
    Refused(String),
    /// Đã gửi mà không thấy trả lời.
    Silent,
    /// Chưa gửi được.
    NotSent(String),
    /// App không được phép gửi.
    Blocked(Outcome),
}

pub(super) type Answer = (u64, Result<(), Failure>);

struct Waiting {
    tag: u64,
    /// Số thứ tự trong khung của Sony.
    sequence: Option<u32>,
    inquiry: bool,
    until: Instant,
}

pub(super) struct Visca {
    exit: Exit,
    wire: ViscaWire,
    host: String,
    port: u16,
    address: u8,
    socket: Option<Socket>,
    sequence: u32,
    waiting: VecDeque<Waiting>,
    answers: VecDeque<Answer>,
    /// Vừa nhận được bất cứ thứ gì từ camera.
    heard: bool,
    /// Kết nối vừa mở lại, nên không biết camera còn đang quay hay không.
    reopened: bool,
}

enum Socket {
    Udp(Udp),
    Tcp(Tcp, Splitter),
}

pub(super) struct Vmix {
    gate: Gate,
    client: CommandClient,
    pub input: InputRef,
    results: mpsc::UnboundedSender<Answer>,
    inbox: mpsc::UnboundedReceiver<Answer>,
}

pub(super) enum Link {
    Visca(Visca),
    Vmix(Vmix),
}

impl Link {
    pub fn new(link: &CameraLink, exit: &Exit, gate: &Gate, client: &CommandClient) -> Self {
        match link {
            CameraLink::Visca {
                wire,
                host,
                port,
                address,
                ..
            } => Self::Visca(Visca {
                exit: exit.clone(),
                wire: *wire,
                host: host.clone(),
                port: *port,
                address: *address,
                socket: None,
                sequence: 0,
                waiting: VecDeque::new(),
                answers: VecDeque::new(),
                heard: false,
                reopened: false,
            }),
            CameraLink::Vmix { input } => {
                let (results, inbox) = mpsc::unbounded_channel();
                Self::Vmix(Vmix {
                    gate: gate.clone(),
                    client: client.clone(),
                    input: input.clone().unwrap_or_default(),
                    results,
                    inbox,
                })
            }
        }
    }

    /// Gửi ngay và không chờ. Kết quả tới sau qua [`Link::next`], đúng một lần cho mỗi `tag`.
    /// Trả về dạng chữ của những gì đã gửi.
    pub async fn send(&mut self, tag: u64, job: &Job) -> String {
        match (self, job) {
            (Self::Visca(link), Job::Visca(command)) => link.send(tag, *command).await,
            (Self::Vmix(link), Job::Vmix(call)) => link.send(tag, call.clone()),
            _ => unreachable!("việc luôn được tạo đúng kiểu đường truyền"),
        }
    }

    /// Kết quả kế tiếp. Hủy giữa chừng không làm mất kết quả nào.
    pub async fn next(&mut self) -> Answer {
        match self {
            Self::Visca(link) => link.next().await,
            Self::Vmix(link) => match link.inbox.recv().await {
                Some(answer) => answer,
                None => pending().await,
            },
        }
    }

    pub fn take_heard(&mut self) -> bool {
        match self {
            Self::Visca(link) => std::mem::take(&mut link.heard),
            Self::Vmix(_) => false,
        }
    }

    pub fn take_reopened(&mut self) -> bool {
        match self {
            Self::Visca(link) => std::mem::take(&mut link.reopened),
            Self::Vmix(_) => false,
        }
    }
}

impl Vmix {
    fn send(&self, tag: u64, call: Call) -> String {
        let text = describe(&call);
        let endpoint = match self.gate.open() {
            Ok(endpoint) => endpoint,
            Err(reason) => {
                let _ = self
                    .results
                    .send((tag, Err(Failure::Blocked(blocked(reason)))));
                return text;
            }
        };
        let (client, results) = (self.client.clone(), self.results.clone());
        // Mỗi lệnh một tác vụ, để lệnh dừng không phải chờ lệnh trước được trả lời.
        tokio::spawn(async move {
            let result = match client.call(&endpoint, &call).await {
                Sent::Done => Ok(()),
                Sent::Rejected(detail) => Err(Failure::Refused(detail)),
                Sent::Unknown(_) => Err(Failure::Silent),
                Sent::NotSent(detail) => Err(Failure::NotSent(detail)),
            };
            let _ = results.send((tag, result));
        });
        text
    }
}

pub(super) fn hex(bytes: &[u8]) -> String {
    let bytes: Vec<_> = bytes.iter().map(|b| format!("{b:02X}")).collect();
    bytes.join(" ")
}

impl From<Fault> for Failure {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Refused(refusal) => Self::Blocked(refusal.into()),
            Fault::NotSent(detail) | Fault::Rejected(detail) => Self::NotSent(detail),
            Fault::Unknown(_) => Self::Silent,
        }
    }
}

impl Visca {
    async fn open(&mut self) -> Result<(), Fault> {
        if self.socket.is_some() {
            return Ok(());
        }
        self.socket = Some(match self.wire {
            ViscaWire::Tcp => {
                let stream = self.exit.tcp(&self.host, self.port, CONNECT).await?;
                Socket::Tcp(stream, Splitter::default())
            }
            _ => Socket::Udp(self.exit.udp(&self.host, self.port).await?),
        });
        self.reopened = true;
        if self.wire == ViscaWire::Sony {
            self.restart_numbers().await?;
        }
        Ok(())
    }

    /// Đặt lại số thứ tự gói. Lệnh kế tiếp mang số 1.
    async fn restart_numbers(&mut self) -> Result<(), Fault> {
        self.sequence = 0;
        self.write(&reset()).await
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<(), Fault> {
        let sent = match &mut self.socket {
            Some(Socket::Udp(socket)) => socket.send(bytes).await,
            Some(Socket::Tcp(stream, _)) => stream.send(bytes).await,
            None => Err(Fault::NotSent(String::new())),
        };
        if matches!(sent, Err(Fault::NotSent(_) | Fault::Unknown(_))) {
            self.lose();
        }
        sent
    }

    /// Kết nối đã hỏng. Những lệnh đang chờ coi như không có trả lời.
    fn lose(&mut self) {
        if matches!(self.socket, Some(Socket::Udp(_))) {
            return;
        }
        self.socket = None;
        for waiting in self.waiting.drain(..) {
            self.answers.push_back((waiting.tag, Err(Failure::Silent)));
        }
    }

    async fn send(&mut self, tag: u64, command: Command) -> String {
        let packet = command.packet(self.address);
        let text = hex(&packet);
        let sent = match self.open().await {
            Ok(()) => {
                let (bytes, sequence) = match self.wire {
                    ViscaWire::Sony => {
                        self.sequence = self.sequence.wrapping_add(1);
                        let kind = match command.is_inquiry() {
                            true => FrameKind::Inquiry,
                            false => FrameKind::Command,
                        };
                        let frame = wrap_sony(kind, self.sequence, &packet);
                        (frame, Some(self.sequence))
                    }
                    _ => (packet, None),
                };
                // Ghi vào danh sách chờ trước khi gửi, vì trả lời có thể tới ngay.
                self.waiting.push_back(Waiting {
                    tag,
                    sequence,
                    inquiry: command.is_inquiry(),
                    until: Instant::now() + ANSWER,
                });
                let sent = self.write(&bytes).await;
                if sent.is_err() {
                    self.waiting.retain(|w| w.tag != tag);
                    self.answers.retain(|(other, _)| *other != tag);
                }
                sent
            }
            Err(fault) => Err(fault),
        };
        if let Err(fault) = sent {
            self.answers.push_back((tag, Err(fault.into())));
        }
        text
    }

    async fn next(&mut self) -> Answer {
        loop {
            if let Some(answer) = self.answers.pop_front() {
                return answer;
            }
            let now = Instant::now();
            if let Some(at) = self.waiting.iter().position(|w| w.until <= now) {
                let late = self.waiting.remove(at).expect("vừa tìm thấy");
                return (late.tag, Err(Failure::Silent));
            }
            let deadline = self.waiting.iter().map(|w| w.until).min();
            let received = tokio::select! {
                received = receive(&mut self.socket) => received,
                () = until(deadline) => continue,
            };
            match received {
                Ok(bytes) if !bytes.is_empty() => self.read(&bytes).await,
                // UDP: Windows báo ở đây khi không có gì nghe ở cổng đó. Nghỉ một chút rồi chờ tiếp.
                _ if matches!(self.socket, Some(Socket::Udp(_))) => {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                _ => self.lose(),
            }
        }
    }

    async fn read(&mut self, bytes: &[u8]) {
        self.heard = true;
        if self.wire == ViscaWire::Sony {
            match read_sony(bytes) {
                Some((FrameKind::Reply, sequence, payload)) => {
                    if let Some(reply) = Reply::read(payload) {
                        self.settle(reply, |w| w.sequence == Some(sequence));
                    }
                }
                // Camera thấy số thứ tự không đúng, ví dụ vừa khởi động lại: đặt lại từ đầu, còn
                // lệnh đó coi như bị bỏ.
                Some((FrameKind::Control, sequence, [0x0f, _])) => {
                    self.settle(Reply::Failed(ViscaError::BufferFull), |w| {
                        w.sequence == Some(sequence)
                    });
                    let _ = self.restart_numbers().await;
                }
                _ => {}
            }
            return;
        }
        let packets = match &mut self.socket {
            Some(Socket::Tcp(_, splitter)) => splitter.push(bytes),
            _ => Splitter::default().push(bytes),
        };
        for reply in packets.iter().filter_map(|packet| Reply::read(packet)) {
            // Gói trần không mang số, nhưng camera trả lời đúng thứ tự nhận.
            let inquiry = reply == Reply::Answer;
            self.settle(reply, |w| w.inquiry == inquiry);
        }
    }

    /// Lệnh đầu tiên khớp `which` đã có trả lời này.
    fn settle(&mut self, reply: Reply, which: impl Fn(&Waiting) -> bool) {
        let result = match reply {
            // Lệnh đã xong ở lần báo nhận.
            Reply::Done => return,
            Reply::Ack | Reply::Answer => Ok(()),
            Reply::Failed(ViscaError::BufferFull) => Err(Failure::Busy),
            Reply::Failed(error) => Err(Failure::Refused(format!("{error:?}"))),
        };
        if let Some(at) = self.waiting.iter().position(which) {
            let done = self.waiting.remove(at).expect("vừa tìm thấy");
            self.answers.push_back((done.tag, result));
        }
    }
}

async fn receive(socket: &mut Option<Socket>) -> std::io::Result<Vec<u8>> {
    match socket {
        Some(Socket::Udp(socket)) => socket.receive().await,
        Some(Socket::Tcp(stream, _)) => stream.receive().await,
        None => pending().await,
    }
}

pub(super) async fn until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at.into()).await,
        None => pending().await,
    }
}
