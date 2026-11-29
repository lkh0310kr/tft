//! The frame buffer shared with the GPUI client.

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};

use memmap2::{MmapMut, MmapOptions};
use tft_browser::ipc::{FrameHeader, FRAME_HEADER_SIZE, FRAME_MAGIC, FRAME_VERSION};

pub struct FrameWriter {
    path: PathBuf,
    map: Option<MmapMut>,
}

impl FrameWriter {
    pub fn new(path: PathBuf) -> Self {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        Self { path, map: None }
    }

    pub fn write(&mut self, width: u32, height: u32, generation: u64, data: &[u8]) -> bool {
        let len = width as usize * height as usize * 4;
        if data.len() < len {
            return false;
        }
        if self
            .map
            .as_ref()
            .is_none_or(|map| map.len() < FRAME_HEADER_SIZE + len)
            && !self.resize(FRAME_HEADER_SIZE + len)
        {
            return false;
        }
        let Some(map) = self.map.as_mut() else {
            return false;
        };
        let mut header = FrameHeader {
            magic: FRAME_MAGIC,
            version: FRAME_VERSION,
            seq: generation.wrapping_mul(2).wrapping_add(1),
            width,
            height,
            generation,
            reserved: 0,
        };
        map[..FRAME_HEADER_SIZE].copy_from_slice(header.as_bytes());
        map[FRAME_HEADER_SIZE..FRAME_HEADER_SIZE + len].copy_from_slice(&data[..len]);
        header.seq = header.seq.wrapping_add(1);
        map[..FRAME_HEADER_SIZE].copy_from_slice(header.as_bytes());
        true
    }

    fn resize(&mut self, len: usize) -> bool {
        let file = match OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&self.path)
        {
            Ok(file) => file,
            Err(_) => return false,
        };
        if file.set_len(len as u64).is_err() {
            return false;
        }
        let Ok(map) = (unsafe { MmapOptions::new().map_mut(&file) }) else {
            return false;
        };
        self.map = Some(map);
        true
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}
