//! The chunks of a file, and the bitmap that remembers which of them are done.
//!
//! Two rules live here, and both are decisions rather than arithmetic:
//!
//! * **A zero-byte file is one empty chunk.** Not zero chunks. The reason is
//!   the resume: a transfer's unit is a chunk, and a file with no chunk would
//!   have nothing for the scheduler to schedule, nothing for the journal to
//!   record and nothing for "is it complete?" to answer. An empty chunk is a
//!   chunk that transfers zero bytes and is still marked done.
//! * **Every offset is a `u64`.** A file larger than 4 GiB is ordinary, and
//!   the arithmetic that computes a chunk's offset must not wrap. The last
//!   chunk of a file is **short** — it holds the remainder and not a whole
//!   chunk, so the sum of the chunk lengths is exactly the file's size.
//!
//! The bitmap is a bitset of chunk **indices**, not of bytes: a file of 100
//! 000 chunks is 12.5 KiB of bitmap, and the bitmap is what the journal writes
//! and what a resume reads back.

/// One chunk of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunk {
    /// The chunk's number, counted from zero.
    pub index: u64,
    /// The chunk's offset **in the file**, in bytes.
    pub offset: u64,
    /// The chunk's length in bytes — the remainder for the last chunk.
    pub len: u64,
}

/// The chunks of a file of `size` bytes, cut into pieces of `chunk_size` bytes.
///
/// * The **last** chunk is short: it holds what is left over.
/// * A **zero-byte** file is **one** chunk of zero bytes (see the module doc).
/// * The offsets are `u64`, so a file of more than 4 GiB is exact.
///
/// # Panics
///
/// Panics when `chunk_size` is zero — a chunk size of zero has no answer, and
/// the alternative (an empty list, or an endless loop) is a bug that shows up
/// later and somewhere else. A chunk size comes from `transfer.chunk_size_kb`,
/// whose schema range starts at 256, so this cannot happen through the
/// settings.
pub fn chunks_for(size: u64, chunk_size: u64) -> Vec<Chunk> {
    assert!(
        chunk_size > 0,
        "a chunk size of zero has no answer: the chunk size comes from \
         `transfer.chunk_size_kb`, whose range starts above zero"
    );
    if size == 0 {
        // One **empty** chunk — see the module doc.
        return vec![Chunk {
            index: 0,
            offset: 0,
            len: 0,
        }];
    }
    let count = size.div_ceil(chunk_size);
    let mut chunks = Vec::with_capacity(count as usize);
    for index in 0..count {
        let offset = index * chunk_size;
        // The last chunk holds the remainder; every other one is whole.
        let len = chunk_size.min(size - offset);
        chunks.push(Chunk { index, offset, len });
    }
    chunks
}

/// Which chunks of a file are done.
///
/// A bitset over the chunk **indices**. `Vec<u64>` rather than `Vec<bool>`:
/// a file of 100 000 chunks is 12.5 KiB this way and 100 000 bytes the other
/// way, and the bitmap is written to the journal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChunkBitmap {
    words: Vec<u64>,
}

impl ChunkBitmap {
    /// A bitmap with room for `count` chunks, none of them done.
    pub fn with_chunks(count: u64) -> Self {
        let words = count.div_ceil(64) as usize;
        Self {
            words: vec![0; words],
        }
    }

    /// The number of chunks this bitmap has room for.
    pub fn capacity(&self) -> u64 {
        (self.words.len() as u64) * 64
    }

    /// Marks the chunk `index` as done. An index beyond the bitmap is
    /// **ignored** rather than a panic: the bitmap is asked about a chunk
    /// number that came from somewhere else, and a panic there would take the
    /// whole transfer down over a number.
    pub fn mark_done(&mut self, index: u64) {
        if let Some(word) = self.word_mut(index) {
            *word |= 1u64 << (index % 64);
        }
    }

    /// Marks the chunk `index` as **not** done.
    ///
    /// The counterpart of [`ChunkBitmap::mark_done`], and it is what a
    /// **resume** needs: the journal says a chunk is done and the file says
    /// its bytes are not there, and the file is the truth.
    pub fn clear_done(&mut self, index: u64) {
        if let Some(word) = self.word_mut(index) {
            *word &= !(1u64 << (index % 64));
        }
    }

    /// Whether the chunk `index` is done. An index beyond the bitmap is not
    /// done — it was never transferred.
    pub fn is_done(&self, index: u64) -> bool {
        match self.word(index) {
            Some(word) => word & (1u64 << (index % 64)) != 0,
            None => false,
        }
    }

    /// The number of chunks that are done.
    pub fn done_count(&self) -> u64 {
        self.words
            .iter()
            .map(|w| w.count_ones() as u64)
            .sum::<u64>()
    }

    /// The lowest chunk index that is **not** done, or `None` when every chunk
    /// of the bitmap is done.
    pub fn first_missing(&self) -> Option<u64> {
        for (word_index, word) in self.words.iter().enumerate() {
            if *word != u64::MAX {
                let bit = (!word).trailing_zeros() as u64;
                return Some(word_index as u64 * 64 + bit);
            }
        }
        None
    }

    fn word(&self, index: u64) -> Option<u64> {
        self.words.get((index / 64) as usize).copied()
    }

    fn word_mut(&mut self, index: u64) -> Option<&mut u64> {
        self.words.get_mut((index / 64) as usize)
    }
}

/// A file's chunks and which of them are done.
///
/// The **size** and the **chunk size** are kept beside the bitmap because the
/// bitmap alone cannot answer "how many bytes are done?" — the last chunk is
/// short, and only the file's size says by how much.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkSet {
    bits: ChunkBitmap,
    size: u64,
    chunk_size: u64,
}

impl ChunkSet {
    /// A set for a file of `size` bytes cut into pieces of `chunk_size` bytes.
    ///
    /// # Panics
    ///
    /// Panics when `chunk_size` is zero — the same reason as `chunks_for`.
    pub fn new(size: u64, chunk_size: u64) -> Self {
        assert!(
            chunk_size > 0,
            "a chunk size of zero has no answer: the chunk size comes from \
             `transfer.chunk_size_kb`, whose range starts above zero"
        );
        let count = if size == 0 {
            // One empty chunk — see the module doc.
            1
        } else {
            size.div_ceil(chunk_size)
        };
        Self {
            bits: ChunkBitmap::with_chunks(count),
            size,
            chunk_size,
        }
    }

    /// The file's size in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The size of one chunk in bytes.
    pub fn chunk_size(&self) -> u64 {
        self.chunk_size
    }

    /// The number of chunks the file has.
    pub fn chunk_count(&self) -> u64 {
        if self.size == 0 {
            1
        } else {
            self.size.div_ceil(self.chunk_size)
        }
    }

    /// The chunks of the file, in order.
    pub fn chunks(&self) -> Vec<Chunk> {
        chunks_for(self.size, self.chunk_size)
    }

    /// The bitmap of the chunks that are done.
    pub fn bits(&self) -> &ChunkBitmap {
        &self.bits
    }

    /// Marks the chunk `index` as done.
    pub fn mark_done(&mut self, index: u64) {
        self.bits.mark_done(index);
    }

    /// Marks the chunk `index` as **not** done.
    ///
    /// The counterpart of [`ChunkSet::mark_done`]: a chunk the journal says
    /// is done and the file says is not there is not done.
    pub fn clear_done(&mut self, index: u64) {
        self.bits.clear_done(index);
    }

    /// The offset **one past** the last byte of the chunk `index`.
    ///
    /// It is the chunk's offset plus its length, and the last chunk is
    /// **short**: its end is the end of the file. A chunk is *really* in a
    /// file of `size` bytes when this number is not greater than the size —
    /// which is how a resume decides which of the journal's done chunks are
    /// really there.
    pub fn chunk_end(&self, index: u64) -> u64 {
        let offset = index * self.chunk_size;
        if offset >= self.size {
            offset
        } else {
            offset + self.chunk_size.min(self.size - offset)
        }
    }

    /// Whether the chunk `index` is done.
    pub fn is_done(&self, index: u64) -> bool {
        self.bits.is_done(index)
    }

    /// The number of the **first** chunk that is not done — the one a resume
    /// starts at — or `None` when the file is complete.
    pub fn next_missing(&self) -> Option<u64> {
        self.bits
            .first_missing()
            .filter(|i| *i < self.chunk_count())
    }

    /// How many bytes of the file are done.
    ///
    /// The **short last chunk** is why this is not `done_count × chunk_size`:
    /// the last chunk holds the remainder, and a file whose size is not a
    /// multiple of the chunk size would be over-counted.
    pub fn done_bytes(&self) -> u64 {
        let count = self.chunk_count();
        let mut total = 0u64;
        for index in 0..count {
            if self.is_done(index) {
                total += self.chunk_len(index);
            }
        }
        total
    }

    /// Whether every chunk of the file is done.
    pub fn is_complete(&self) -> bool {
        self.done_bytes() == self.size && self.next_missing().is_none()
    }

    /// The length of the chunk `index` — the remainder for the last one.
    fn chunk_len(&self, index: u64) -> u64 {
        let offset = index * self.chunk_size;
        if offset >= self.size {
            0
        } else {
            self.chunk_size.min(self.size - offset)
        }
    }
}
