//! Reads the host's shared frame file into a stable BGRA buffer.

use std::fs::File;
use std::path::Path;

use memmap2::{Mmap, MmapOptions};
use tft_browser::ipc::{header_from_bytes, FRAME_HEADER_SIZE, FRAME_MAGIC};

pub struct FrameReader {
    path: std::path::PathBuf,
    map: Option<Mmap>,
    len: usize,
}

pub struct Frame {
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl FrameReader {
    pub fn new(path: std::path::PathBuf) -> Self {
        Self {
            path,
            map: None,
            len: 0,
        }
    }

    pub fn set_path(&mut self, path: std::path::PathBuf) {
        if self.path != path {
            self.path = path;
            self.map = None;
            self.len = 0;
        }
    }

    pub fn next(&mut self, after: u64) -> Option<Frame> {
        self.ensure_map()?;
        let map = self.map.as_ref()?;
        let header = header_from_bytes(&map[..FRAME_HEADER_SIZE.min(map.len())])?;
        if header.magic != FRAME_MAGIC || header.seq % 2 == 1 {
            return None;
        }
        if header.generation <= after || header.width == 0 || header.height == 0 {
            return None;
        }
        let len = header.width as usize * header.height as usize * 4;
        if map.len() < FRAME_HEADER_SIZE + len {
            return None;
        }
        let seq = header.seq;
        let data = map[FRAME_HEADER_SIZE..FRAME_HEADER_SIZE + len].to_vec();
        let after_header = header_from_bytes(&map[..FRAME_HEADER_SIZE])?;
        if after_header.seq != seq {
            return None;
        }
        Some(Frame {
            generation: header.generation,
            width: header.width,
            height: header.height,
            data,
        })
    }

    fn ensure_map(&mut self) -> Option<()> {
        let file = File::open(&self.path).ok()?;
        let len = file.metadata().ok()?.len() as usize;
        if len == 0 {
            return None;
        }
        if self.map.is_none() || len != self.len {
            self.map = Some(unsafe { MmapOptions::new().map(&file).ok()? });
            self.len = len;
        }
        Some(())
    }
}

#[allow(dead_code)]
pub fn exists(path: &Path) -> bool {
    path.is_file()
}
