//! Network message helpers for reading and writing Tibia protocol packets.

// =============================================================================
// OutputMessage - builds outgoing packets
// =============================================================================

pub struct OutputMessage {
    buf: Vec<u8>,
}

impl OutputMessage {
    pub fn new() -> Self {
        Self {
            buf: Vec::with_capacity(256),
        }
    }

    pub fn add_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn add_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn add_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn add_bytes(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// Add a Tibia-style string: [u16 length][bytes]
    pub fn add_string(&mut self, s: &str) {
        self.add_u16(s.len() as u16);
        self.buf.extend_from_slice(s.as_bytes());
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }
}

impl Default for OutputMessage {
    fn default() -> Self {
        Self::new()
    }
}

// =============================================================================
// InputMessage - reads incoming packets
// =============================================================================

#[allow(dead_code)]
pub struct InputMessage {
    buf: Vec<u8>,
    pos: usize,
    end: usize,
}

#[allow(dead_code)]
impl InputMessage {
    pub fn new(data: Vec<u8>) -> Self {
        let end = data.len();
        Self {
            buf: data,
            pos: 0,
            end,
        }
    }

    pub fn from_slice(data: &[u8], start: usize, end: usize) -> Self {
        Self {
            buf: data.to_vec(),
            pos: start,
            end,
        }
    }

    pub fn remaining(&self) -> usize {
        self.end.saturating_sub(self.pos)
    }

    pub fn remaining_bytes(&self) -> &[u8] {
        if self.pos >= self.end {
            &[]
        } else {
            &self.buf[self.pos..self.end]
        }
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    pub fn buffer(&self) -> &[u8] {
        &self.buf
    }

    pub fn get_u8(&mut self) -> u8 {
        if self.pos >= self.end {
            return 0;
        }
        let v = self.buf[self.pos];
        self.pos += 1;
        v
    }

    pub fn peek_u16(&self) -> u16 {
        if self.pos + 2 > self.end {
            return 0;
        }
        u16::from_le_bytes([self.buf[self.pos], self.buf[self.pos + 1]])
    }

    /// Peek at the next `n` bytes without consuming them.
    pub fn peek_bytes(&self, n: usize) -> &[u8] {
        let end = (self.pos + n).min(self.end);
        &self.buf[self.pos..end]
    }

    pub fn get_u16(&mut self) -> u16 {
        if self.pos + 2 > self.end {
            return 0;
        }
        let v = u16::from_le_bytes([self.buf[self.pos], self.buf[self.pos + 1]]);
        self.pos += 2;
        v
    }

    pub fn get_u32(&mut self) -> u32 {
        if self.pos + 4 > self.end {
            return 0;
        }
        let v = u32::from_le_bytes([
            self.buf[self.pos],
            self.buf[self.pos + 1],
            self.buf[self.pos + 2],
            self.buf[self.pos + 3],
        ]);
        self.pos += 4;
        v
    }

    pub fn get_u64(&mut self) -> u64 {
        if self.pos + 8 > self.end {
            return 0;
        }
        let v = u64::from_le_bytes([
            self.buf[self.pos],
            self.buf[self.pos + 1],
            self.buf[self.pos + 2],
            self.buf[self.pos + 3],
            self.buf[self.pos + 4],
            self.buf[self.pos + 5],
            self.buf[self.pos + 6],
            self.buf[self.pos + 7],
        ]);
        self.pos += 8;
        v
    }

    pub fn get_string(&mut self) -> String {
        let len = self.get_u16() as usize;
        if self.pos + len > self.end {
            return String::new();
        }
        let s = String::from_utf8_lossy(&self.buf[self.pos..self.pos + len]).to_string();
        self.pos += len;
        s
    }

    pub fn skip(&mut self, n: usize) {
        self.pos = (self.pos + n).min(self.end);
    }

    pub fn get_bytes(&mut self, n: usize) -> Vec<u8> {
        if self.pos + n > self.end {
            return vec![];
        }
        let data = self.buf[self.pos..self.pos + n].to_vec();
        self.pos += n;
        data
    }
}
