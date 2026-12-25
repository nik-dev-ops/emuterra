/// A **fake serial port** for `--capture-serial`.
///
/// It is the shape a capture needs and a device that no test may open: a read
/// says **nothing yet**, a write is accepted and dropped, and the line settings
/// are the caller's. Nothing here touches a device or a file.
pub(super) struct CaptureSerialPort {
    pub(super) name: String,
    pub(super) line: emuterra_serial::LineSettings,
}

impl std::io::Read for CaptureSerialPort {
    // Never has data: reads always report that no bytes are available.
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            "the capture port has nothing to say",
        ))
    }
}

impl std::io::Write for CaptureSerialPort {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl emuterra_serial::SerialPort for CaptureSerialPort {
    fn settings(&self) -> emuterra_serial::LineSettings {
        self.line
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn set_settings(
        &mut self,
        settings: &emuterra_serial::LineSettings,
    ) -> Result<(), emuterra_serial::PortError> {
        self.line = *settings;
        Ok(())
    }

    fn try_read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Ok(0)
    }
}

/// Opens the capture's fake port; it never fails, and no device is opened.
pub(super) fn open_capture_serial(
    name: &str,
    line: &emuterra_serial::LineSettings,
) -> Result<CaptureSerialPort, emuterra_serial::PortError> {
    Ok(CaptureSerialPort {
        name: name.to_string(),
        line: *line,
    })
}

/// Hands the command line to the window that is already running.
///
/// The **hosts** on the command line are opened there, one `OpenTab` each; a
/// command line with no hosts raises the window with a `Status`, so that
/// `emuterra-gui` on its own brings the running window forward.
///
/// The client **retries once**: the window may be busy with another client's
/// question, and a hand-over that failed because the window was slow would
/// leave the person with nothing.
pub(super) fn hand_over(
    endpoint: &emuterra_ipc::Endpoint,
    hosts: &[String],
    timeout: std::time::Duration,
    max_message: u64,
) -> Result<(), String> {
    let mut client = emuterra_ipc::Client::new(endpoint.clone(), timeout, 1, max_message);
    if hosts.is_empty() {
        let answer = client
            .call_with_id(unique_id(), emuterra_ipc::Command::Status)
            .map_err(|e| e.to_string())?;
        return match answer.response {
            emuterra_ipc::Response::Ok(_) => Ok(()),
            emuterra_ipc::Response::Err { message, .. } => Err(message),
        };
    }
    for host in hosts {
        let answer = client
            .call_with_id(
                unique_id(),
                emuterra_ipc::Command::OpenTab {
                    hosts: vec![host.clone()],
                    layout: None,
                    focus: true,
                    title: None,
                },
            )
            .map_err(|e| e.to_string())?;
        if let emuterra_ipc::Response::Err { message, .. } = answer.response {
            return Err(message);
        }
    }
    Ok(())
}

/// An id that no other request of this machine carries.
///
/// ## Why the client's own counter is not enough
///
/// The client's counter starts at **one** in **every** process, and the
/// window's dedup table is **shared by every client of the socket**. So two
/// clients that both start at one would have their second requests answered
/// from the first's answers — and a hand-over that was answered with the
/// `Ping` of the question before it would open no tab at all, and say that
/// it had.
///
/// The id is therefore **unique per request**: the clock's nanoseconds mixed
/// with the process's own id, which is the same rule the command line's
/// `askpass` uses (and the same reason).
pub(super) fn unique_id() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos() as u64)
        .unwrap_or(0);
    nanos ^ (u64::from(std::process::id()) << 32)
}
