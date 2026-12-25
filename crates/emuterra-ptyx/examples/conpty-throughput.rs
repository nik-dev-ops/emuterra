//! Drain a local PowerShell ConPTY without termcore or a window to measure the
//! output ceiling below the renderer.

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::io;
    use std::time::{Duration, Instant};

    let mut args = std::env::args_os().skip(1);
    let payload = args
        .next()
        .ok_or("usage: conpty-throughput <payload-file>")?;
    let timeout = args
        .next()
        .and_then(|value| value.to_string_lossy().parse::<u64>().ok())
        .unwrap_or(300);
    let path = std::path::PathBuf::from(payload);
    let path_literal = path.to_string_lossy().replace('\'', "''");
    let command = format!(
        "$content=[IO.File]::ReadAllText('{path_literal}'); [Console]::WriteLine('BEGIN'); [Console]::Write($content); [Console]::WriteLine('END')"
    );

    let mut command_line = emuterra_ptyx::PtyCommand::new("powershell.exe");
    command_line = command_line.args(["-NoProfile", "-Command", &command]);
    command_line = command_line.size(emuterra_ptyx::PtySize::new(80, 24));
    let mut pair = emuterra_ptyx::spawn(&command_line)?;
    let child_pid = pair.child.pid();
    pair.master.set_nonblocking(true)?;

    let deadline = Instant::now() + Duration::from_secs(timeout);
    let mut started = None;
    let mut output_bytes = 0u64;
    let mut marker_tail = Vec::with_capacity(32);
    let mut buffer = [0u8; 16 * 1024];
    let mut answered_cursor_query = false;
    let elapsed;
    loop {
        if Instant::now() >= deadline {
            return Err(format!(
                "timed out after {timeout}s; child pid={child_pid}, bytes={output_bytes}"
            )
            .into());
        }
        match pair.master.read(&mut buffer) {
            Ok(0) => return Err("ConPTY closed before END marker".into()),
            Ok(count) => {
                let chunk = &buffer[..count];
                output_bytes += count as u64;
                marker_tail.extend_from_slice(chunk);
                if marker_tail.len() > 32 {
                    marker_tail.drain(..marker_tail.len() - 32);
                }
                if !answered_cursor_query
                    && marker_tail.windows(4).any(|window| window == b"\x1b[6n")
                {
                    let reply = b"\x1b[1;1R";
                    if pair.master.write(reply)? != reply.len() {
                        return Err("short write answering cursor-position query".into());
                    }
                    answered_cursor_query = true;
                }
                if started.is_none() && marker_tail.windows(5).any(|window| window == b"BEGIN") {
                    started = Some(Instant::now());
                }
                if marker_tail.windows(3).any(|window| window == b"END") {
                    elapsed = started.ok_or("END arrived without BEGIN")?.elapsed();
                    break;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        }
    }

    let payload_bytes = std::fs::metadata(&path)?.len();
    let mib = payload_bytes as f64 / (1024.0 * 1024.0);
    println!(
        "headless_conpty payload_bytes={payload_bytes} output_bytes={output_bytes} write_seconds={:.3} throughput_mib_s={:.3} child_pid={child_pid}",
        elapsed.as_secs_f64(),
        mib / elapsed.as_secs_f64(),
    );
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("conpty-throughput is a Windows-only benchmark");
}
