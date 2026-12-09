//! Linux backend: talks to the kernel's hidraw interface directly (no C libraries).

use std::fs::OpenOptions;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};

use crate::api::{SKYRC_PID, SKYRC_VID};

pub const ACCESS_HINT: &str = "Make sure you have permissions on /dev/hidraw*.\n\
     Tip: Run with sudo or set up udev rules.";

pub struct Transport {
    fd: OwnedFd,
}

impl Transport {
    pub fn find_device() -> Option<PathBuf> {
        let entries = std::fs::read_dir("/sys/class/hidraw").ok()?;
        for entry in entries.flatten() {
            let uevent_path = entry.path().join("device/uevent");
            if let Ok(content) = std::fs::read_to_string(&uevent_path) {
                for line in content.lines() {
                    if let Some(id_str) = line.strip_prefix("HID_ID=") {
                        let parts: Vec<&str> = id_str.split(':').collect();
                        if parts.len() >= 3 {
                            if let (Ok(vid), Ok(pid)) = (
                                u16::from_str_radix(parts[1], 16),
                                u16::from_str_radix(parts[2], 16),
                            ) {
                                if vid == SKYRC_VID && pid == SKYRC_PID {
                                    let dev_name = entry.file_name();
                                    return Some(PathBuf::from("/dev").join(dev_name));
                                }
                            }
                        }
                    }
                }
            }
        }
        None
    }

    pub fn open(path: &Path) -> Result<Self, std::io::Error> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;

        // Set non-blocking mode
        let fd = file.as_raw_fd();
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFL, 0);
            if flags >= 0 {
                libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
            }
        }

        Ok(Self { fd: file.into() })
    }

    /// Discard any pending input reports.
    pub fn drain(&self) {
        let mut pollfd = libc::pollfd {
            fd: self.fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        loop {
            let ret = unsafe { libc::poll(&mut pollfd, 1, 50) };
            if ret <= 0 {
                break;
            }
            let mut buf = [0u8; 65];
            let n = unsafe {
                libc::read(
                    self.fd.as_raw_fd(),
                    buf.as_mut_ptr() as *mut libc::c_void,
                    65,
                )
            };
            if n <= 0 {
                break;
            }
        }
    }

    /// Write one 65-byte packet (report ID 0x00 followed by 64 data bytes).
    pub fn write(&self, buf: &[u8; 65]) -> Result<(), std::io::Error> {
        let n = unsafe {
            libc::write(
                self.fd.as_raw_fd(),
                buf.as_ptr() as *const libc::c_void,
                65,
            )
        };
        if n < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }

    /// Read one raw packet. Returns the buffer and the number of bytes read,
    /// or `None` on timeout.
    pub fn read_raw(&self, timeout_ms: i32) -> Result<Option<([u8; 65], usize)>, std::io::Error> {
        let mut pollfd = libc::pollfd {
            fd: self.fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let ret = unsafe { libc::poll(&mut pollfd, 1, timeout_ms) };
        if ret < 0 {
            return Err(std::io::Error::last_os_error());
        }
        if ret == 0 {
            return Ok(None);
        }

        let mut buf = [0u8; 65];
        let n = unsafe {
            libc::read(
                self.fd.as_raw_fd(),
                buf.as_mut_ptr() as *mut libc::c_void,
                65,
            )
        };
        if n < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Some((buf, n as usize)))
    }
}
