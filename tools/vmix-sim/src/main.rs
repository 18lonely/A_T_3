use std::{thread::sleep, time::Duration};

use vmix_sim::{Sim, SimOptions};

const HELP: &str = "vMix giả lập (chỉ nghe trên 127.0.0.1)

  --port <số>        cổng HTTP, mặc định 8088
  --push-port <số>   cổng TCP đẩy, mặc định 8099
  --no-push          không mở cổng TCP
  --thumb-port <số>  mở máy chủ ảnh thu nhỏ, cổng mặc định của app là 8098
  --delay-ms <số>    trễ mỗi trả lời HTTP
  --inputs <số>      thêm clip cho đủ số input
  --version <số>     phiên bản vMix tự nhận, mặc định 29.0.0.48
  --as-real          không tự nhận là giả lập, để thử app có khóa lệnh hay không
  --auto <giây>      tự Cut sang camera kế sau mỗi khoảng thời gian

Đổi trạng thái: http://127.0.0.1:8088/api/?Function=Cut&Input=3
Xem mọi yêu cầu đã nhận: http://127.0.0.1:8088/_requests
Xem các lệnh theo thứ tự: http://127.0.0.1:8088/_commands";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut options = SimOptions {
        http_port: 8088,
        push_port: Some(8099),
        ..Default::default()
    };
    let mut auto = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--version" {
            options.version = args.next().ok_or("--version cần một phiên bản")?;
            continue;
        }
        let mut value = || -> Result<u64, String> {
            let text = args.next().ok_or(format!("{arg} cần một số"))?;
            text.parse()
                .map_err(|_| format!("{arg}: \"{text}\" không phải số"))
        };
        match arg.as_str() {
            "--port" => options.http_port = value()?.try_into()?,
            "--push-port" => options.push_port = Some(value()?.try_into()?),
            "--no-push" => options.push_port = None,
            "--thumb-port" => options.thumb_port = Some(value()?.try_into()?),
            "--delay-ms" => options.delay = Duration::from_millis(value()?),
            "--inputs" => options.inputs = value()?.try_into()?,
            "--as-real" => options.pose_as_real = true,
            "--auto" => auto = Some(Duration::from_secs(value()?.max(1))),
            _ => {
                println!("{HELP}");
                return Ok(());
            }
        }
    }
    let sim = Sim::start(options)?;
    println!("HTTP http://127.0.0.1:{}/api/", sim.http_port);
    match sim.push_port {
        Some(port) => println!("TCP  127.0.0.1:{port}"),
        None => println!("TCP  tắt"),
    }
    if let Some(port) = sim.thumb_port {
        println!("Ảnh  http://127.0.0.1:{port}/key/<khóa>.jpg");
    }
    for camera in ["2", "3", "1"].iter().cycle() {
        sleep(auto.unwrap_or(Duration::MAX));
        sim.call("Cut", Some(camera))?;
    }
    Ok(())
}
