use std::{thread::sleep, time::Duration};

use device_sim::{DeviceSim, Ports};

const HELP: &str = "Camera VISCA và thiết bị tally giả lập (chỉ nghe trên 127.0.0.1)

  --sony <số>       VISCA over IP của Sony, mặc định 52381
  --udp <số>        VISCA qua UDP, mặc định 1259
  --tcp <số>        VISCA qua TCP, mặc định 5678
  --tally-udp <số>  nhận tally qua UDP, OSC, TSL, mặc định 4000
  --tally-tcp <số>  nhận tally qua TCP, mặc định 4001
  --web <số>        trang điều khiển và nhận tally qua HTTP, mặc định 4080
  --rtsp <số>       hình của camera qua RTSP cho fake-ffmpeg, mặc định 4554
  --srt <số>        hình của camera qua UDP cho fake-ffmpeg, mặc định 4560

Xem các gói đã nhận:   http://127.0.0.1:4080/_seen
Xem trạng thái camera: http://127.0.0.1:4080/_cameras
Camera thôi trả lời:   http://127.0.0.1:4080/_set?camera=tcp&mute=1
Camera tắt nguồn:      http://127.0.0.1:4080/_set?camera=tcp&off=1

Hình của trường quay ảo, camera quay thì khuôn mặt vẽ dịch theo:
  http://127.0.0.1:4080/_picture/sony.jpg   (cũng có udp.jpg, tcp.jpg)
Cho người đi qua lại 12 độ mỗi bên, một vòng 10 giây:
  http://127.0.0.1:4080/_set?people=0&walk=12:10
Hai người: people=-10,15. Không có ai: people=
Hình đứng, treo: /_set?camera=sony&feed=frozen, feed=hang, trở lại: feed=live
Rơi một phần mười gói: /_set?camera=udp&loss=0.1. Zoom gần: view=12";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut ports = Ports {
        sony: 52381,
        udp: 1259,
        tcp: 5678,
        tally_udp: 4000,
        tally_tcp: 4001,
        web: 4080,
        rtsp: 4554,
        srt: 4560,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let port = match arg.as_str() {
            "--sony" => &mut ports.sony,
            "--udp" => &mut ports.udp,
            "--tcp" => &mut ports.tcp,
            "--tally-udp" => &mut ports.tally_udp,
            "--tally-tcp" => &mut ports.tally_tcp,
            "--web" => &mut ports.web,
            "--rtsp" => &mut ports.rtsp,
            "--srt" => &mut ports.srt,
            _ => {
                println!("{HELP}");
                return Ok(());
            }
        };
        let value = args.next().ok_or(format!("{arg} cần một số"))?;
        *port = value.parse()?;
    }
    let sim = DeviceSim::start(ports)?;
    println!(
        "VISCA  Sony UDP {}, UDP {}, TCP {}",
        sim.ports.sony, sim.ports.udp, sim.ports.tcp
    );
    println!(
        "Tally  UDP {}, TCP {}",
        sim.ports.tally_udp, sim.ports.tally_tcp
    );
    println!("Trang  http://127.0.0.1:{}/_seen", sim.ports.web);
    loop {
        sleep(Duration::MAX);
    }
}
