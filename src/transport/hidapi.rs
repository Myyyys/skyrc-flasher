//! Non-Linux backend (macOS): uses the `hidapi` crate, which wraps IOKit's HID manager.

use std::ffi::CString;
use std::path::{Path, PathBuf};

use hidapi::{HidApi, HidDevice};

use crate::api::{SKYRC_PID, SKYRC_VID};

pub const ACCESS_HINT: &str = "If the charger is connected but cannot be opened, check that your terminal app is allowed\n\
     under System Settings > Privacy & Security > Input Monitoring.";

fn to_io(e: hidapi::HidError) -> std::io::Error {
    std::io::Error::other(e.to_string())
}

pub struct Transport {
    // Field order matters: `dev` must drop before `_api`.
    dev: HidDevice,
    _api: HidApi,
}

impl Transport {
    pub fn find_device() -> Option<PathBuf> {
        let api = HidApi::new().ok()?;
        // Filter by hand: VID 0 is treated as a wildcard by some hidapi helpers.
        let found = api
            .device_list()
            .find(|d| d.vendor_id() == SKYRC_VID && d.product_id() == SKYRC_PID)
            .map(|d| PathBuf::from(d.path().to_string_lossy().into_owned()));
        found
    }

    pub fn open(path: &Path) -> Result<Self, std::io::Error> {
        let api = HidApi::new().map_err(to_io)?;
        let cpath = CString::new(path.to_string_lossy().as_bytes())
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
        let dev = api.open_path(&cpath).map_err(to_io)?;
        Ok(Self { dev, _api: api })
    }

    /// Discard any pending input reports.
    pub fn drain(&self) {
        let mut buf = [0u8; 65];
        while let Ok(n) = self.dev.read_timeout(&mut buf, 50) {
            if n == 0 {
                break;
            }
        }
    }

    /// Write one 65-byte packet (report ID 0x00 followed by 64 data bytes).
    pub fn write(&self, buf: &[u8; 65]) -> Result<(), std::io::Error> {
        self.dev.write(buf).map_err(to_io)?;
        Ok(())
    }

    /// Read one raw packet. Returns the buffer and the number of bytes read,
    /// or `None` on timeout.
    pub fn read_raw(&self, timeout_ms: i32) -> Result<Option<([u8; 65], usize)>, std::io::Error> {
        let mut buf = [0u8; 65];
        let n = self.dev.read_timeout(&mut buf, timeout_ms).map_err(to_io)?;
        if n == 0 {
            return Ok(None);
        }
        Ok(Some((buf, n)))
    }
}
