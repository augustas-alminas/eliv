use crate::modes::ModeTracker;
use bytes::Bytes;
use std::collections::VecDeque;

/// Bounded FIFO byte ring buffer used to replay recent PTY output on WebSocket reconnect.
///
/// Output that no longer fits is dropped from the front, but first read by a [`ModeTracker`], so a replay
/// can restore the terminal modes that the dropped bytes had set.
#[derive(Debug)]
pub struct RingBuffer {
    max_bytes: usize,
    buf: VecDeque<u8>,
    dropped: ModeTracker,
}

impl RingBuffer {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes: max_bytes.max(1024),
            buf: VecDeque::with_capacity(max_bytes.min(65_536)),
            dropped: ModeTracker::default(),
        }
    }

    pub fn push(&mut self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        if data.len() >= self.max_bytes {
            let keep_from = data.len() - self.max_bytes;
            let (a, b) = self.buf.as_slices();
            self.dropped.feed(a);
            self.dropped.feed(b);
            self.dropped.feed(&data[..keep_from]);
            self.buf.clear();
            self.buf.extend(&data[keep_from..]);
            return;
        }
        let overflow = (self.buf.len() + data.len()).saturating_sub(self.max_bytes);
        if overflow > 0 {
            let (a, b) = self.buf.as_slices();
            let from_a = overflow.min(a.len());
            self.dropped.feed(&a[..from_a]);
            self.dropped.feed(&b[..overflow - from_a]);
            self.buf.drain(..overflow);
        }
        self.buf.extend(data);
    }

    /// The bytes a client replays into a freshly reset terminal: the modes set by output that has since been
    /// dropped (and the head of a sequence cut at the drop point), then the retained output.
    pub fn snapshot(&self) -> Bytes {
        let prefix = self.dropped.restore_prefix();
        let mut out = Vec::with_capacity(prefix.len() + self.buf.len());
        out.extend_from_slice(&prefix);
        let (a, b) = self.buf.as_slices();
        out.extend_from_slice(a);
        out.extend_from_slice(b);
        Bytes::from(out)
    }

    /// True once older output has been dropped: the snapshot then rebuilds only the tail of what was drawn.
    pub fn is_truncated(&self) -> bool {
        self.dropped.has_dropped_output()
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retains_trailing_bytes_within_capacity() {
        let mut ring = RingBuffer::new(1024);
        let first = vec![b'a'; 700];
        let second = vec![b'b'; 500];
        ring.push(&first);
        ring.push(&second);
        assert_eq!(ring.len(), 1024);
        let snap = ring.snapshot();
        assert_eq!(&snap[..524], &vec![b'a'; 524][..]);
        assert_eq!(&snap[524..], &vec![b'b'; 500][..]);
        assert!(ring.is_truncated());
    }

    #[test]
    fn snapshot_restores_modes_set_by_dropped_output() {
        let mut ring = RingBuffer::new(1024);
        assert!(!ring.is_truncated());
        ring.push(b"\x1b[?1049h\x1b[?1000h\x1b[?1006h");
        assert!(!ring.is_truncated());
        // Enough repaint output to push the startup sequences out, in pieces that straddle the ring's wrap.
        for _ in 0..40 {
            ring.push(b"\x1b[1;1H\x1b[38;5;196mframe line of a full-screen program\x1b[0m\x1b[K");
        }
        assert!(ring.is_truncated());
        let snap = ring.snapshot();
        assert!(snap.starts_with(b"\x1b[?1049h\x1b[?1000h\x1b[?1006h"));
        assert!(snap.len() <= 1024 + 64);

        // One push larger than the ring drops everything before its own tail.
        let mut big = RingBuffer::new(1024);
        big.push(b"\x1b[?2004h");
        let mut flood = b"\x1b[?1049h".to_vec();
        flood.extend(std::iter::repeat_n(b'x', 4096));
        big.push(&flood);
        assert!(big.snapshot().starts_with(b"\x1b[?1049h\x1b[?2004hxxx"));
    }

    #[test]
    fn snapshot_completes_a_sequence_cut_at_the_drop_point() {
        let mut ring = RingBuffer::new(1024);
        let mut first = vec![b'a'; 1000];
        first.extend_from_slice(b"\x1b[38;5;196mred");
        ring.push(&first);
        // Drops the 'a's and the first four bytes of the colour sequence.
        ring.push(&vec![b'b'; 1014]);
        let snap = ring.snapshot();
        assert!(snap.starts_with(b"\x1b[38;5;196mred"), "{:?}", &snap[..20]);
    }
}
